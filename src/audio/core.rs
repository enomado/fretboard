//! Platform-agnostic analysis core shared by the native and wasm engines.
//!
//! `SharedState` is the snapshot the UI reads (behind `Arc<Mutex<…>>`); the two
//! pipelines turn a stream of mono `f32` samples into that snapshot. On native a
//! background thread drives them; on wasm the Web Audio callback does — but the
//! analysis (FFT/YIN/resonator + all the publishing/waterfall bookkeeping) is
//! identical, which is the whole point of keeping it here rather than per-engine.
//!
//! `Arc<Mutex<…>>` and the atomics are used on wasm too: it is single-threaded
//! there, so the mutex never contends, but the types compile and the pipeline
//! code stays byte-identical across targets.

use std::collections::VecDeque;
use std::sync::atomic::{
    AtomicU32,
    Ordering,
};
use std::sync::{
    Arc,
    Mutex,
};

use rustfft::FftPlanner;
// `web_time::Instant` re-exports `std` on native/Android and uses
// `performance.now()` on wasm, where `std::time::Instant` panics.
use web_time::{
    Duration,
    Instant,
};

use crate::audio::dsp::analysis_math::{
    frequency_to_note,
    note_bucket_labels,
};
use crate::audio::dsp::melody::{
    MelodyTape,
    MelodyTracker,
    TapeFrame,
    TapeWindows,
};
use crate::audio::dsp::onset::OnsetDetector;
use crate::audio::dsp::pitch::{
    HIGHEST_TRACKED_FREQUENCY,
    LOWEST_TRACKED_FREQUENCY,
};
use crate::audio::dsp::pyin::PitchTracker;
use crate::audio::dsp::resonator::{
    ResonatorAnalyzer,
    ResonatorSnapshot,
    ResonatorViewSettings,
};
use crate::audio::dsp::rtswipe::{
    RtSwipe,
    WindowAlignment,
};
use crate::audio::dsp::segmenter::NoteSegmenter;
use crate::audio::dsp::sieve::HarmonicSieve;
use crate::audio::dsp::spectral_yin;
use crate::audio::dsp::spectrum::spectrum_bars_for_window;
use crate::audio::dsp::swipe::SalienceFrame;
use crate::audio::dsp::window_frontend::WindowFrontend;
use crate::audio::sample_rate::SampleRate;
use crate::audio::types::{
    AnalysisSettings,
    AudioStatus,
    MelodyFrame,
    MelodyHistory,
    NoteLine,
    PitchFrontend,
    SalienceHeat,
    TunerReading,
};
use crate::core_types::note::AccidentalStyle;
use crate::core_types::pitch::{
    Hz,
    Midi,
};

// ------------------------------------------------------------------
// Конфигурация анализа
// ------------------------------------------------------------------
pub(crate) const MAX_WINDOW_SIZE: usize = 16384;
pub(crate) const WATERFALL_HISTORY: usize = 52;
pub(crate) const ANALYSIS_INTERVAL: Duration = Duration::from_millis(40);
pub(crate) const SILENCE_RMS_THRESHOLD: f32 = 0.0;
pub(crate) const INPUT_WAVEFORM_HISTORY: usize = 2048;
/// Below this normalized input level the melody line is **silent**.
///
/// This is the real silence gate, and it has to be an *absolute* level: the engine
/// never declares silence itself (`SILENCE_RMS_THRESHOLD == 0.0`), and the bank's
/// column is normalized to its own max, so it reports *some* fundamental for room
/// noise. Nothing downstream can reconstruct silence from the bank's output alone.
///
/// It lives here, and not in the panels, because the melody line's segmentation is
/// decided here now: a decision needs to know when the sound stopped. It was
/// duplicated verbatim in both melody panels, which also meant the `MelodyTracker`
/// upstream ran its leap/slip hysteresis on room noise through every rest — the
/// panels hid that by gating the *result*, but the tracker's state had already
/// absorbed it. Gating the input instead means silence properly ends the phrase.
pub(super) const MELODY_LEVEL_GATE: f32 = 0.02;

/// How far behind the sound a bank frame's evidence runs — what a take recorded with
/// `TapeWindows::Centred` takes off a bank frame's timestamp. The bank has no window to
/// centre: its resonators ring up and down, so its frame describes a moment already past.
///
/// **Measured, not derived:** the lag at which the offline bank line scores best against
/// MDB-stem-synth, and the same on two corpora with different registers — violin (14
/// stems, 87.16 → 88.11 %) and voice (60 stems, 81.61 → 86.61 %), on an 8 ms lag grid
/// (`docs/pitch_benchmark.md`, «О2а»). One number for every pitch is the coarse form:
/// the ring-down is constant-Q, so the true delay falls with pitch
/// (`resonator::tests::bank_latency_probe`: 8–29 ms), but per-stem best lags move the
/// violin total by about 0.1 point, so the finer form has nothing to win there.
///
/// ⚠ A lag-sweep peak is the delay *plus* an envelope bias, not a group delay
/// (`docs/pitch_benchmark.md`, "A lag-sweep peak is not a group delay"). That is the
/// right quantity here — it is where the line agrees with the notes — and the wrong one
/// to quote as the bank's latency.
const BANK_TAPE_DELAY: Duration = Duration::from_millis(16);

// ------------------------------------------------------------------
// Данные, которые UI читает через AudioEngine
// ------------------------------------------------------------------
pub(crate) struct SharedState {
    pub(crate) status:              AudioStatus,
    pub(crate) reading:             Option<TunerReading>,
    pub(crate) input_waveform:      VecDeque<f32>,
    pub(crate) waterfall:           VecDeque<Vec<f32>>,
    pub(crate) note_waterfall:      VecDeque<Vec<f32>>,
    pub(crate) spiral_waterfall:    VecDeque<Vec<f32>>,
    pub(crate) resonator_spectrum:  Vec<f32>,
    pub(crate) resonator_waterfall: VecDeque<Vec<f32>>,
    pub(crate) resonator_labels:    Vec<String>,
    /// pYIN's octave opinion for the melody line: `(fractional_midi, voiced
    /// probability)`, or `None` before the first reading.
    ///
    /// Kept here as MIDI rather than Hz because the two publish paths run at
    /// different cadences on different threads: the 40 ms pYIN path owns the concert
    /// pitch it was computed against and writes this, and the 16 ms bank path reads
    /// it without needing the settings at all. See `dsp::melody`.
    pub(crate) octave_anchor:       Option<(f32, f32)>,
    /// Marries the two into the melody line's played note. Driven **only** by the
    /// bank's ~16 ms publish path, which is the cadence its leap/slip hysteresis is
    /// counted in — see [`MelodyTracker`].
    pub(crate) melody:              MelodyTracker,
    /// Cuts the melody line into written notes. Like [`Self::melody`], driven **only**
    /// by the bank's publish path — its note timers are specified in seconds, so the
    /// cadence it is called at is what fixes their timescale. See [`NoteSegmenter`].
    pub(crate) segmenter:           NoteSegmenter,
    /// Last line [`Self::segmenter`] produced, kept so the 40 ms pYIN path can re-stamp
    /// it onto the reading it rebuilds instead of recomputing (which would
    /// double-count the segmenter's timers) or blanking it.
    pub(crate) note_line:           NoteLine,
    /// The engine's monotonic attack counter, written by the 40 ms analysis path and
    /// read by the 16 ms bank path (which is what feeds it to [`Self::segmenter`]).
    ///
    /// Here rather than only on the reading because the two planes run at different
    /// cadences on different threads — the same reason [`Self::octave_anchor`] is.
    pub(crate) onset_seq:           u64,
    /// Every bank frame of the melody line, for the panels that draw its *history*
    /// rather than its instant — read with [`SharedState::melody_since`].
    ///
    /// It exists because a panel sampling the melody once per UI frame does not
    /// see the melody: the bank publishes at ~62 Hz, so a 60 fps panel silently drops
    /// a few percent of its frames and a 30 fps one drops **half**. The trills and
    /// vibrato that are the whole point of the fast path were being decimated by the
    /// renderer's clock. Same rule as `dsp::melody` and `dsp::segmenter` (see
    /// `note_detection.md` §4), one layer further out: what the audio produced is not
    /// the UI's to sample.
    pub(crate) melody_history:      MelodyHistory,
    /// Next [`MelodyFrame::seq`]. Monotonic for the life of the engine, and NOT
    /// cleared by [`Self::reset`] — see the field's docs: it answers a delivery
    /// question, and a consumer's cursor outlives any one stream. `MelodyFrame::t` is
    /// the one that restarts, because it is about the audio.
    pub(crate) melody_seq:          u64,
    pub(crate) smoothed_frequency:  Option<Hz>,
    /// A frame per publish — the one the melody decoder was handed, or its centred
    /// counterpart (`melody::TapeWindows`) — kept for [`melody::decode_tape`] to decide
    /// the whole take again with its future in view. `None` — and free — unless a caller
    /// asked for it (`test_rig::Rig::record_tape`): the live path never pays for a take it
    /// will not re-decode. Not cleared by [`Self::reset`]; the tape decoder sees the restarted
    /// sample clock and ends the phrase there itself.
    ///
    /// [`melody::decode_tape`]: crate::audio::dsp::melody::take_decode::decode_tape
    pub(crate) melody_tape:         Option<MelodyTape>,
}

impl SharedState {
    pub(crate) fn new() -> Self {
        Self {
            status:              AudioStatus::Idle,
            reading:             None,
            input_waveform:      VecDeque::with_capacity(INPUT_WAVEFORM_HISTORY),
            waterfall:           VecDeque::with_capacity(WATERFALL_HISTORY),
            note_waterfall:      VecDeque::with_capacity(WATERFALL_HISTORY),
            spiral_waterfall:    VecDeque::with_capacity(WATERFALL_HISTORY),
            resonator_spectrum:  Vec::new(),
            resonator_waterfall: VecDeque::with_capacity(WATERFALL_HISTORY),
            resonator_labels:    Vec::new(),
            octave_anchor:       None,
            melody:              MelodyTracker::default(),
            segmenter:           NoteSegmenter::default(),
            note_line:           NoteLine::default(),
            onset_seq:           0,
            melody_history:      MelodyHistory::default(),
            melody_seq:          0,
            smoothed_frequency:  None,
            melody_tape:         None,
        }
    }

    /// The melody line's frames newer than `after`, oldest → newest — see
    /// [`MelodyHistory::since`] for why this is a cursor rather than a drain.
    pub(crate) fn melody_since(&self, after: Option<u64>) -> Vec<MelodyFrame> {
        self.melody_history.since(after)
    }

    /// Drop all accumulated analysis and mark the engine as actively listening.
    /// Called when a capture (re)starts so stale spectra/waterfalls from the
    /// previous device don't bleed into the new stream.
    pub(crate) fn reset(&mut self) {
        self.reading = None;
        self.input_waveform.clear();
        self.waterfall.clear();
        self.note_waterfall.clear();
        self.spiral_waterfall.clear();
        self.resonator_spectrum.clear();
        self.resonator_waterfall.clear();
        self.resonator_labels.clear();
        self.octave_anchor = None;
        self.melody = MelodyTracker::default();
        self.segmenter = NoteSegmenter::default();
        self.note_line = NoteLine::default();
        self.onset_seq = 0;
        // The frames go: they were heard through the previous device, and the new
        // stream's sample clock starts over, so keeping them would splice two
        // unrelated moments together. `melody_seq` deliberately does NOT go with
        // them — a panel's cursor survives the switch, and rewinding the counter
        // would make every frame of the new stream look already-seen to it.
        self.melody_history.clear();
        self.smoothed_frequency = None;
        self.status = AudioStatus::Listening;
    }
}

// Used by the native engine; the wasm worker reports errors a different way, so
// it's dead code in wasm builds only — `expect` there keeps the exemption from
// outliving that fact, and native builds still warn if the callers disappear.
#[cfg_attr(
    target_arch = "wasm32",
    expect(
        dead_code,
        reason = "only the native engine reports errors through SharedState"
    )
)]
pub(crate) fn set_shared_error(shared: &Arc<Mutex<SharedState>>, msg: &str) {
    shared.lock().unwrap().status = AudioStatus::Error(msg.to_owned());
}

/// Связи обоих пайплайнов с остальным движком — одни и те же четыре ручки у
/// native-воркеров, wasm-воркера и тестового стенда.
///
/// - `shared` — снимок для UI: пайплайны в него публикуют.
/// - `settings` — ручки анализа: читаются (и санитизируются) на каждом пуше.
/// - `input_gain` — множитель входа (биты `f32`), пишет UI, оба пайплайна умножают на него.
/// - `input_level` — сглаженный уровень (биты `f32`): пишет [`AnalysisPipeline`],
///   читает [`ResonatorPipeline`] как гейт тишины мелодической линии.
///
/// `Clone` дешёвый (четыре `Arc`): каждый поток держит свою копию тех же объектов.
#[derive(Clone)]
pub(crate) struct PipelineLinks {
    pub(crate) shared:      Arc<Mutex<SharedState>>,
    pub(crate) settings:    Arc<Mutex<AnalysisSettings>>,
    pub(crate) input_gain:  Arc<AtomicU32>,
    pub(crate) input_level: Arc<AtomicU32>,
}

impl PipelineLinks {
    /// Свежий набор: пустой снимок, дефолтные настройки, заданный гейн, уровень 0.
    pub(crate) fn new(input_gain: f32) -> Self {
        Self {
            shared:      Arc::new(Mutex::new(SharedState::new())),
            settings:    Arc::new(Mutex::new(AnalysisSettings::default())),
            input_gain:  Arc::new(AtomicU32::new(input_gain.to_bits())),
            input_level: Arc::new(AtomicU32::new(0.0f32.to_bits())),
        }
    }

    fn sanitized_settings(&self) -> AnalysisSettings {
        self.settings.lock().unwrap().clone().sanitized()
    }

    fn input_gain(&self) -> f32 {
        f32::from_bits(self.input_gain.load(Ordering::Relaxed))
    }

    pub(crate) fn input_level(&self) -> f32 {
        f32::from_bits(self.input_level.load(Ordering::Relaxed))
    }
}

// ------------------------------------------------------------------
// Pipelines: чистые функции, ничего аудио-специфичного.
// ------------------------------------------------------------------
pub(crate) struct ResonatorPipeline {
    analyzer:          ResonatorAnalyzer,
    /// The alternative note frontend (`PitchFrontend::RtSwipe`). Fed the **same** samples as
    /// the bank on every push so its rolling history stays warm and a switch is instant, but
    /// only *scored* (`frame()` runs eight FFTs) at publish time when it is the active
    /// frontend — so the parallel run costs a memcpy per push while the bank is selected.
    rtswipe:           RtSwipe,
    /// H6 curve frontend. Like RT-SWIPE, fed continuously and scored only when selected.
    sieve:             HarmonicSieve,
    /// The A4 `rtswipe` was built against. Its ladder and grid are cut from the concert
    /// pitch, so a retune has to rebuild it — see [`Self::sync_settings`], which mirrors the
    /// bank's own rebuild-on-settings-change.
    rtswipe_ref:       Hz,
    /// No publication yet is a real state. Backdating an Instant by 16 ms panics
    /// in a freshly started web worker whose performance clock is younger than that.
    last_publish:      Option<Instant>,
    created_at:        Instant,
    /// The **audio clock**: samples this pipeline has actually processed, and the rate
    /// to read them at. `samples_seen / sample_rate` is the timestamp handed to the
    /// melody segmenter, and it is the reason a note's duration is now a musical
    /// quantity rather than a count of renderer ticks (see `dsp::segmenter`).
    ///
    /// Counts *processed* samples, so it stalls while the bank is parked (no consumer
    /// asking) — deliberately: while parked nothing downstream of it runs either, and
    /// a clock that ran on regardless would expire the held note of whatever phrase
    /// was playing when the panel was closed. It is monotonic whenever it is read.
    sample_rate:       SampleRate,
    samples_seen:      u64,
    window_frontend:   WindowFrontend,
    selected_frontend: PitchFrontend,
    /// Samples until the next fixed-hop frame of the selected window detector.
    until_frame:       usize,
}

pub(crate) struct AnalysisPipeline {
    buffer:        VecDeque<f32>,
    /// None until the first complete window is analysed, which is immediately due.
    last_analysis: Option<Instant>,
    planner:       FftPlanner<f32>,
    sample_rate:   SampleRate,
    // Probabilistic-YIN tracker: the octave-robust, HMM-smoothed pitch source that
    // replaced plain YIN + the `smooth_frequency` EMA. Stateful (carries the
    // Viterbi trellis across frames), so it lives on the per-stream pipeline.
    pitch_tracker: PitchTracker,
    // Energy-attack onset detector + a monotonic counter bumped on each onset. The
    // UI diffs the counter to spot a new attack (splitting re-bowed repeats), so
    // the value on the reading is a sequence number, not a per-frame flag.
    onset:         OnsetDetector,
    onset_seq:     u64,
}

#[derive(Clone, Copy, Debug)]
struct PitchEstimate {
    frequency_hz: Hz,
    clarity:      f32,
}

#[derive(Clone, Debug)]
struct AnalysisFrame {
    pitch:            Option<PitchEstimate>,
    spectrum:         Vec<f32>,
    note_spectrum:    Vec<f32>,
    spiral_spectrum:  Vec<f32>,
    // Камертон момента анализа: нота считается после сглаживания частоты
    // (в publish_*), а settings туда не доходят — несём значение во фрейме.
    concert_pitch_hz: Hz,
    // Стиль знаков альтерации (диезы/бемоли) на момент кадра — как и камертон,
    // нужен при подписи нот в publish_*, куда settings не доходят.
    accidental:       AccidentalStyle,
    // Monotonic onset counter as of this frame (see `AnalysisPipeline::onset_seq`).
    onset_seq:        u64,
}

impl ResonatorPipeline {
    pub(crate) fn new(sample_rate: SampleRate) -> Self {
        // A4 = 440 until the first settings sync tells us the user's concert pitch; the bank
        // starts the same way (`ResonatorViewSettings::default`), and `sync_settings` rebuilds
        // both the instant a real value arrives.
        let rtswipe_ref = Hz::A4_STANDARD;
        Self {
            analyzer: ResonatorAnalyzer::new(sample_rate),
            rtswipe: RtSwipe::new(sample_rate, rtswipe_ref),
            sieve: HarmonicSieve::frontend(sample_rate, rtswipe_ref),
            rtswipe_ref,
            last_publish: None,
            created_at: Instant::now(),
            sample_rate,
            samples_seen: 0,
            window_frontend: WindowFrontend::new(sample_rate),
            selected_frontend: PitchFrontend::default(),
            until_frame: 0,
        }
    }

    /// Feed samples; `now` is the publish gate's clock.
    ///
    /// The gate (`update_ms` between publishes) is on the *wall* clock in production —
    /// see `MelodyFrame::t` — so the engines pass `Instant::now()`. Taking `now` as an
    /// argument is what lets the test rig drive it off the sample count instead: a rig
    /// that paced wall time with `thread::sleep` made the publish cadence, and with it
    /// the frame-counted hysteresis downstream, depend on how far the sleep overslept
    /// under a loaded test runner.
    pub(crate) fn push_samples(
        &mut self,
        samples: impl IntoIterator<Item = f32>,
        now: Instant,
        links: &PipelineLinks,
    ) {
        let shared = &links.shared;
        let analysis_settings = links.sanitized_settings();
        self.sync_settings(&analysis_settings, shared);

        let frontend = analysis_settings.resonator.frontend;
        if self.selected_frontend != frontend {
            self.selected_frontend = frontend;
            self.until_frame = 0;
            self.window_frontend = WindowFrontend::new(self.sample_rate);
            let mut state = shared.lock().unwrap();
            // A detector switch is a phrase boundary even when two methods happen
            // to share β/grid. No old decision, note or history crosses it.
            state.melody = MelodyTracker::default();
            state.segmenter = NoteSegmenter::default();
            state.note_line = NoteLine::default();
            state.melody_history.clear();
            if let Some(reading) = state.reading.as_mut() {
                reading.note_line = NoteLine::default();
            }
        }

        // A take being recorded for the offline decoder may ask for centred windows
        // (`TapeWindows`). Read once per push; the live path's answer is `None`.
        let centred_tape = shared
            .lock()
            .unwrap()
            .melody_tape
            .as_ref()
            .is_some_and(|tape| tape.windows == TapeWindows::Centred);

        let gain = links.input_gain();
        let samples: Vec<f32> = samples.into_iter().map(|sample| sample * gain).collect();
        if let Some(hop_ms) = frontend.hop_ms() {
            let hop = self.sample_rate.samples_in(Duration::from_millis(hop_ms));
            let mut remaining = samples.as_slice();
            while !remaining.is_empty() {
                if self.until_frame == 0 {
                    self.until_frame = hop;
                }
                let count = self.until_frame.min(remaining.len());
                let (block, rest) = remaining.split_at(count);
                self.process_samples(block, analysis_settings.resonator.reassign);
                self.until_frame -= count;
                remaining = rest;
                if self.until_frame != 0 {
                    continue;
                }
                let evidence = self.window_frontend.frame(
                    frontend,
                    analysis_settings.window_size,
                    analysis_settings.concert_pitch_hz,
                );
                publish_resonator_snapshot(
                    shared,
                    self.analyzer
                        .snapshot(analysis_settings.resonator.reassign, analysis_settings.accidental),
                    FrontendFrame {
                        source: evidence.frame,
                        frontend,
                        gamma: analysis_settings.resonator.gamma,
                        raw: evidence.raw,
                        // One window, ending at the newest sample: the same frame *is* the
                        // centred one for the instant half a window ago.
                        tape: TapeEvidence::Same {
                            delay: if centred_tape {
                                self.sample_rate.duration_of(
                                    match frontend {
                                        PitchFrontend::Pyin => analysis_settings.window_size,
                                        PitchFrontend::SpectralYin => spectral_yin::WINDOW_SAMPLES,
                                        _ => unreachable!("only window frontends have a fixed hop"),
                                    } / 2,
                                )
                            } else {
                                Duration::ZERO
                            },
                        },
                    },
                    analysis_settings.resonator.history,
                    links.input_level(),
                    self.samples_seen as f64 / self.sample_rate.0 as f64,
                );
            }
            return;
        }
        self.process_samples(&samples, analysis_settings.resonator.reassign);
        // Keep RT-SWIPE's rolling history warm on every push, whichever frontend is active:
        // a switch must be able to score the very next frame, and this is only a memcpy. The
        // eight FFTs of `frame()` are deferred to publish, and only when it is the frontend.

        let publish_interval = Duration::from_millis(analysis_settings.resonator.update_ms);
        // Preserve the original 16 ms head start, including when update_ms > 16,
        // without inventing a timestamp before the worker's clock epoch.
        let elapsed = match self.last_publish {
            Some(last) => now.duration_since(last),
            None => now.duration_since(self.created_at) + Duration::from_millis(16),
        };
        if elapsed < publish_interval {
            return;
        }
        self.last_publish = Some(now);
        let frontend = analysis_settings.resonator.frontend;
        // Score only the selected alternative. The bank's snapshot still drives the
        // spectrum display regardless of which frontend supplies the note evidence.
        let source = match frontend {
            PitchFrontend::ResonatorBank => None,
            PitchFrontend::RtSwipe => self.rtswipe.frame(),
            PitchFrontend::Sieve => self.sieve.frame(analysis_settings.concert_pitch_hz),
            PitchFrontend::Pyin | PitchFrontend::SpectralYin => {
                unreachable!("fixed-hop source handled above")
            }
        };
        // The level the 40 ms analysis plane last measured. Up to one analysis hop
        // stale, which is exactly what the panels' own gate read before it moved here
        // — same atomic, same staleness, one copy of the rule instead of two.
        let level = links.input_level();
        let tape = match frontend {
            // Eight windows of different lengths: centring them is a different frame, not
            // a different timestamp, so the tape's is scored separately.
            PitchFrontend::RtSwipe if centred_tape => {
                TapeEvidence::Recomputed {
                    frame: self.rtswipe.frame_aligned(WindowAlignment::Centred),
                    delay: self.sample_rate.duration_of(self.rtswipe.centred_delay_samples()),
                }
            }
            PitchFrontend::ResonatorBank if centred_tape => {
                TapeEvidence::Same {
                    delay: BANK_TAPE_DELAY,
                }
            }
            _ => {
                TapeEvidence::Same {
                    delay: Duration::ZERO,
                }
            }
        };
        publish_resonator_snapshot(
            shared,
            self.analyzer
                .snapshot(analysis_settings.resonator.reassign, analysis_settings.accidental),
            FrontendFrame {
                source,
                frontend,
                gamma: analysis_settings.resonator.gamma,
                raw: None,
                tape,
            },
            analysis_settings.resonator.history,
            level,
            self.samples_seen as f64 / self.sample_rate.0 as f64,
        );
    }

    fn process_samples(&mut self, samples: &[f32], reassign: bool) {
        self.samples_seen += samples.len() as u64;
        self.analyzer.process_samples(samples, reassign);
        self.rtswipe.process_samples(samples);
        self.sieve.process_samples(samples);
        self.window_frontend.process_samples(samples);
    }

    fn sync_settings(&mut self, settings: &AnalysisSettings, shared: &Arc<Mutex<SharedState>>) {
        let requested = ResonatorViewSettings::from(settings);
        if !self.analyzer.sync_settings(requested) {
            return;
        }
        // A retune reaches RT-SWIPE the same way it reaches the bank: its ladder and grid are
        // cut from A4, so a new concert pitch means a new analyser. The bank only reports a
        // change (returns true above) when a `ResonatorViewSettings` field moved, and the
        // concert pitch is one of them, so this rides the same gate — and toggling the
        // *frontend* alone never gets here, which is right: no grid changed.
        if settings.concert_pitch_hz != self.rtswipe_ref {
            self.rtswipe = RtSwipe::new(self.sample_rate, settings.concert_pitch_hz);
            self.sieve = HarmonicSieve::frontend(self.sample_rate, settings.concert_pitch_hz);
            self.rtswipe_ref = settings.concert_pitch_hz;
        }
        let mut state = shared.lock().unwrap();
        state.resonator_spectrum.clear();
        state.resonator_waterfall.clear();
        state.resonator_labels = self.analyzer.note_labels(settings.accidental);
        // The bank's grid just changed under us, so the melody line's octave
        // dispute is about a reading that no longer exists — start it fresh
        // rather than let it carry into the rebuilt bank. The same goes for the
        // note being held: it was heard through the old grid, and its timers are
        // about to be stamped from a clock that kept running across the rebuild.
        state.melody = MelodyTracker::default();
        state.segmenter = NoteSegmenter::default();
        state.note_line = NoteLine::default();
        // The heat columns in the history are the old grid's: a different length,
        // and a different bin→pitch mapping. A panel drawing them against the new
        // grid's `min_midi..max_midi` would paint them at the wrong pitch.
        state.melody_history.clear();
        let resonator_labels = state.resonator_labels.clone();
        if let Some(reading) = state.reading.as_mut() {
            reading.resonator_spectrum.clear();
            reading.resonator_waterfall.clear();
            reading.resonator_note_labels = resonator_labels;
            reading.note_line = NoteLine::default();
        }
    }
}

impl AnalysisPipeline {
    pub(crate) fn new(sample_rate: SampleRate) -> Self {
        Self {
            buffer: VecDeque::with_capacity(MAX_WINDOW_SIZE * 2),
            last_analysis: None,
            planner: FftPlanner::new(),
            sample_rate,
            pitch_tracker: PitchTracker::new(),
            onset: OnsetDetector::new(),
            onset_seq: 0,
        }
    }

    /// Feed samples; `now` is the analysis gate's clock, passed in for the same reason
    /// as in [`ResonatorPipeline::push_samples`].
    pub(crate) fn push_samples(
        &mut self,
        samples: impl IntoIterator<Item = f32>,
        now: Instant,
        links: &PipelineLinks,
    ) {
        let shared = &links.shared;
        let input_level = &links.input_level;
        let analysis_settings = links.sanitized_settings();
        let gain = links.input_gain();
        let mut recent: Vec<f32> = Vec::new();

        // Применяем гейн без хард-клипа: обрезка в signal-path рождает
        // гармоники, сбивает YIN/FFT. Отрисовка сама клипит на ±1 при ренде.
        for s in samples {
            let scaled = s * gain;
            self.buffer.push_back(scaled);
            recent.push(scaled);
        }

        append_input_waveform(shared, &recent);

        while self.buffer.len() > MAX_WINDOW_SIZE * 2 {
            self.buffer.pop_front();
        }

        if self.buffer.len() < analysis_settings.window_size
            || self
                .last_analysis
                .is_some_and(|last| now.duration_since(last) < ANALYSIS_INTERVAL)
        {
            return;
        }
        self.last_analysis = Some(now);

        let start = self.buffer.len().saturating_sub(analysis_settings.window_size);
        let window: Vec<f32> = self.buffer.iter().skip(start).copied().collect();
        let level = normalized_level(&window);
        let previous_level = f32::from_bits(input_level.load(Ordering::Relaxed));
        let smoothed_level_value = smoothed_level(previous_level, level);
        input_level.store(smoothed_level_value.to_bits(), Ordering::Relaxed);

        // Note-onset (attack) detection off the window RMS. A new onset bumps the
        // monotonic counter the UI diffs to split re-bowed repeats of one pitch.
        //
        // This drives *segmentation only*. It used to be handed to the pitch tracker
        // as well, to put it in an "attack mode" that let the bank lead a leap — but
        // that mode fed the bank's octave straight back to `MelodyTracker` as pYIN's
        // supposedly independent opinion of it. See `PitchTracker::process`.
        let rms = (window.iter().map(|s| s * s).sum::<f32>() / window.len() as f32).sqrt();
        let is_onset = self.onset.detect(rms);
        if is_onset {
            self.onset_seq = self.onset_seq.wrapping_add(1);
        }

        // Pitch via probabilistic YIN (the stateful HMM tracker) — octave-robust and
        // already smoothed, so `publish_analysis_reading` no longer runs the old EMA.
        let pitch = if rms < SILENCE_RMS_THRESHOLD {
            None
        } else {
            self.pitch_tracker
                .process(&window, self.sample_rate)
                .and_then(|(f, c)| {
                    (LOWEST_TRACKED_FREQUENCY..=HIGHEST_TRACKED_FREQUENCY)
                        .contains(&f.0)
                        .then_some(PitchEstimate {
                            frequency_hz: f,
                            clarity:      c,
                        })
                })
        };
        let frame = analyze_window(
            &window,
            self.sample_rate,
            &analysis_settings,
            &mut self.planner,
            pitch,
            self.onset_seq,
        );
        publish_analysis_reading(shared, frame);
    }
}

// ------------------------------------------------------------------
// Чистые функции анализа (FFT / YIN / резонаторы / метки)
// ------------------------------------------------------------------
pub(super) fn normalized_level(window: &[f32]) -> f32 {
    let rms = (window.iter().map(|s| s * s).sum::<f32>() / window.len() as f32).sqrt();
    if rms <= f32::EPSILON {
        return 0.0;
    }
    let db = 20.0 * rms.log10();
    ((db + 54.0) / 48.0).clamp(0.0, 1.0)
}

fn smoothed_level(previous: f32, current: f32) -> f32 {
    let alpha = if current > previous { 0.32 } else { 0.12 };
    previous + (current - previous) * alpha
}

fn analyze_window(
    window: &[f32],
    sample_rate: SampleRate,
    settings: &AnalysisSettings,
    planner: &mut FftPlanner<f32>,
    pitch: Option<PitchEstimate>,
    onset_seq: u64,
) -> AnalysisFrame {
    let (spectrum, note_spectrum, spiral_spectrum) =
        spectrum_bars_for_window(window, sample_rate, settings, planner);

    AnalysisFrame {
        pitch,
        spectrum,
        note_spectrum,
        spiral_spectrum,
        concert_pitch_hz: settings.concert_pitch_hz,
        accidental: settings.accidental,
        onset_seq,
    }
}

fn append_input_waveform(shared: &Arc<Mutex<SharedState>>, samples: &[f32]) {
    if samples.is_empty() {
        return;
    }
    let mut state = shared.lock().unwrap();
    state.input_waveform.extend(samples.iter().copied());
    while state.input_waveform.len() > INPUT_WAVEFORM_HISTORY {
        state.input_waveform.pop_front();
    }
}

fn push_limited_history<T>(history: &mut VecDeque<T>, item: T, max_len: usize) {
    history.push_back(item);
    while history.len() > max_len {
        history.pop_front();
    }
}

fn publish_analysis_reading(shared: &Arc<Mutex<SharedState>>, frame: AnalysisFrame) {
    let mut state = shared.lock().unwrap();
    // pYIN's HMM already smooths and octave-stabilises the pitch, so we take its
    // frequency verbatim (no more EMA). `smoothed_frequency` is now just the
    // last voiced pitch, held through a brief unvoiced gap so the note doesn't
    // blink out between frames.
    let (smoothed_frequency, clarity) = match frame.pitch {
        Some(pitch) => {
            state.smoothed_frequency = Some(pitch.frequency_hz);
            (pitch.frequency_hz, pitch.clarity)
        }
        None => {
            let Some(sf) = state.smoothed_frequency else {
                return;
            };
            (sf, 0.0)
        }
    };

    // pYIN's octave opinion for the melody line. Stored as MIDI against the
    // concert pitch it was measured with, so the 16 ms bank path can snap to it
    // without reaching for the settings. Clarity is pYIN's voiced probability,
    // which is what decides whether the opinion is worth taking at all.
    let anchor_midi = smoothed_frequency.to_midi(frame.concert_pitch_hz).0;
    state.octave_anchor = Some((anchor_midi, clarity));
    // Hand the attack counter to the bank path, which is what feeds it to the
    // segmenter. Onsets are found on this plane (off the window RMS) but consumed
    // on that one, so like `octave_anchor` the value has to cross between them.
    state.onset_seq = frame.onset_seq;
    // Re-stamp what the bank path last computed: this path rebuilds the whole
    // reading every 40 ms, so without this it would blank the bank's 16 ms values.
    // Deliberately NOT recomputed here — the note timers in `NoteSegmenter` are
    // counted in *bank* frames, and driving them from this path too would
    // double-count every one of them.
    let note_line = state.note_line.clone();

    let (note_name, cents) = frequency_to_note(smoothed_frequency, frame.concert_pitch_hz, frame.accidental);
    push_limited_history(&mut state.waterfall, frame.spectrum.clone(), WATERFALL_HISTORY);
    push_limited_history(
        &mut state.note_waterfall,
        frame.note_spectrum.clone(),
        WATERFALL_HISTORY,
    );
    push_limited_history(
        &mut state.spiral_waterfall,
        frame.spiral_spectrum.clone(),
        WATERFALL_HISTORY,
    );
    state.reading = Some(TunerReading {
        frequency_hz: smoothed_frequency,
        note_name,
        cents,
        clarity,
        spectrum: frame.spectrum,
        waterfall: state.waterfall.iter().cloned().collect(),
        note_spectrum: frame.note_spectrum,
        note_waterfall: state.note_waterfall.iter().cloned().collect(),
        spiral_spectrum: frame.spiral_spectrum,
        spiral_waterfall: state.spiral_waterfall.iter().cloned().collect(),
        resonator_spectrum: state.resonator_spectrum.clone(),
        resonator_waterfall: state.resonator_waterfall.iter().cloned().collect(),
        resonator_note_labels: state.resonator_labels.clone(),
        note_labels: note_bucket_labels(frame.accidental),
        onset_seq: frame.onset_seq,
        note_line,
    });
    state.status = AudioStatus::Listening;
}

/// Publish one bank frame: the heat column, the melody line's note, and the written
/// line the segmenter cuts out of it.
///
/// `level` is the absolute input level (the silence gate — see [`MELODY_LEVEL_GATE`]);
/// `now_seconds` is the **audio** clock, off the sample count. This is the only place
/// allowed to drive `melody`/`segmenter`, because both count their timescales in the
/// bank frames this function publishes.
/// The note-frontend inputs for one publish, kept together because they only make sense
/// together: which frame decides the note, which detector it came from, and the display
/// `gamma` its salience layer is drawn with.
struct FrontendFrame {
    /// The alternative frontend's frame. `None` means it found no evidence; it never
    /// authorizes substituting another detector's curve at this frontend's β.
    source:   Option<SalienceFrame>,
    /// Which detector `source` is — it selects the β (`melody::salience_beta`), not inferable
    /// from the frame, because the two frontends' curves are on different scales (see
    /// `dsp::rtswipe`).
    frontend: PitchFrontend,
    /// Display contrast for the salience layer, the same knob the spectrum column gets.
    gamma:    f32,
    raw:      Option<Midi>,
    /// What a recorded take keeps of this publish — read only while one is being recorded.
    tape:     TapeEvidence,
}

/// The frame a recorded take keeps for one publish, and how long before the publish the
/// moment it describes was (`melody::TapeWindows`). The level gate is the publish's either
/// way: the level is itself measured over a window that ends at the publish, so it trails
/// the sound about as far as a centred frame's time does.
enum TapeEvidence {
    /// The frame the live decoder is handed. `delay` is zero for a tape recorded as heard.
    Same { delay: Duration },
    /// A frame scored for the tape alone (`None`: no evidence in it).
    Recomputed {
        frame: Option<SalienceFrame>,
        delay: Duration,
    },
}

fn publish_resonator_snapshot(
    shared: &Arc<Mutex<SharedState>>,
    snapshot: ResonatorSnapshot,
    front: FrontendFrame,
    history_len: usize,
    level: f32,
    now_seconds: f64,
) {
    let FrontendFrame {
        source: melody_override,
        frontend,
        gamma,
        raw,
        tape: tape_evidence,
    } = front;
    let mut state = shared.lock().unwrap();
    state.resonator_spectrum = snapshot.spectrum;
    state.resonator_labels = snapshot.note_labels;
    let resonator_spectrum = state.resonator_spectrum.clone();
    let resonator_labels = state.resonator_labels.clone();
    // What the melody is built from is gated: below the gate the bank is reporting
    // the shape of room noise, and feeding that to the tracker keeps its hysteresis
    // alive through every rest.
    //
    // The melody is handed the frame's whole **salience curve**, not its argmax:
    // the errors left on a real violin are 4–6% near-ties, and a scalar cannot express a
    // tie for continuity to break. See `dsp::melody::SalienceDecoder`.
    //
    // Never substitute the bank when the selected alternative has no evidence.
    let melody_source = match frontend {
        PitchFrontend::ResonatorBank => snapshot.salience.as_ref(),
        _ => melody_override.as_ref(),
    };
    // The roll's salience layer, from the frame that actually decided the note — so it
    // mirrors the *chosen* detector, not always the bank. Built here rather than in the
    // snapshot (which only ever knows the bank) and on the frame's **own** grid: the bank
    // and RT-SWIPE frames disagree about it (a user-narrowed bank vs the fixed pitch
    // domain), and painting one on the other's grid lands the curve at the wrong pitch.
    // Ungated on purpose — the display gate is the panel's (`HEAT_LEVEL_GATE`), the same
    // rule the raw `heat` above is left ungated for. See `SalienceHeat`.
    let salience_heat = melody_source.map(|frame| {
        SalienceHeat {
            data:              frame.display_heat(gamma),
            min_midi:          frame.min_midi(),
            bins_per_semitone: frame.bins_per_semitone(),
        }
    });
    let bank = (level >= MELODY_LEVEL_GATE).then_some(melody_source).flatten();
    let raw_pitch = if frontend.hop_ms().is_some() {
        raw
    } else {
        melody_source
            .and_then(SalienceFrame::argmax)
            .map(|(m, _)| Midi(m))
    };
    // The melody line's whole latency win happens here: the bank publishes every
    // ~16 ms, so the played note is refreshed at the bank's cadence instead of
    // waiting for the 40 ms pYIN rebuild (which is itself ~128 ms behind). This
    // is also the only caller allowed to drive the tracker — see `SharedState::melody`.
    //
    // `now_seconds` is the **audio** clock, and the tracker's Viterbi measures its frame
    // length off it. That is not incidental: the bank's publish cadence is a user-facing
    // slider (`ResonatorSettings::update_ms`, 8..80 ms), and a continuity model with
    // per-frame costs would hand that slider the detector's smoothing — see
    // `dsp::trellis`.
    let octave_anchor = state.octave_anchor;
    if let Some(tape) = state.melody_tape.as_mut() {
        let gated_in = level >= MELODY_LEVEL_GATE;
        let (frame, delay) = match tape_evidence {
            TapeEvidence::Same { delay } => (bank.cloned(), delay),
            TapeEvidence::Recomputed { frame, delay } => (frame.filter(|_| gated_in), delay),
        };
        tape.behind = delay;
        let t = now_seconds - delay.as_secs_f64();
        // A window centred before the take began is mostly the silence the history was
        // initialised with — not a frame of this take.
        if t >= 0.0 {
            tape.frames.push(TapeFrame { t, frame, frontend });
        }
    }
    let melody_pitch = state.melody.update(bank, octave_anchor, now_seconds, frontend);
    // …and the note the melody line is sounding is cut into written notes right
    // here too, on the sample clock. `None` covers silence and a rejected slip
    // alike, which is what the segmenter's release grace is built to absorb.
    let onset_seq = state.onset_seq;
    let note_line = state
        .segmenter
        .update(melody_pitch.map(|(midi, _)| midi), onset_seq, now_seconds);
    state.note_line = note_line.clone();
    // Everything this frame decided, kept as one record for the panels that draw a
    // history. Stamped with the SAMPLE clock — the same `now_seconds` the segmenter
    // just measured the note with, so the line a panel plots and the notes the
    // engine wrote are on one ruler. See `MelodyFrame::t` for why not `seq`.
    let seq = state.melody_seq;
    state.melody_seq += 1;
    state.melody_history.push(MelodyFrame {
        seq,
        t: now_seconds,
        pitch: melody_pitch.map(|(midi, _)| Midi(midi)),
        frontend,
        raw_pitch,
        reference_pitch: None,
        level,
        heat: resonator_spectrum.clone(),
        // The scorer's own view of this same column, for the roll's debug layer. Taken
        // from the snapshot rather than re-scored: re-running SWIPE′ for the picture
        // would make the picture a *different* frame's evidence, drawn under a line it
        // did not decide — which is the exact failure the 1:1 alignment above exists to
        // rule out.
        // Raw, exactly like `heat` above: the display gate is the panel's
        // (`HEAT_LEVEL_GATE`), not the engine's. `MELODY_LEVEL_GATE` gated the copy the
        // *decoder* saw and has no business deciding a picture.
        salience: salience_heat,
    });
    push_limited_history(
        &mut state.resonator_waterfall,
        resonator_spectrum.clone(),
        history_len,
    );
    let resonator_waterfall: Vec<Vec<f32>> = state.resonator_waterfall.iter().cloned().collect();

    if let Some(reading) = state.reading.as_mut() {
        reading.resonator_spectrum = resonator_spectrum;
        reading.resonator_waterfall = resonator_waterfall;
        reading.resonator_note_labels = resonator_labels;
        reading.note_line = note_line;
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;
    use crate::audio::test_rig::Rig;

    /// A bowed-string-ish tone: a fundamental plus the partials that make the bank's
    /// harmonic scoring do real work.
    fn violin_tone(frequency_hz: f32, sample_rate: SampleRate, len: usize) -> Vec<f32> {
        use std::f32::consts::TAU;
        let partials = [1.0f32, 0.8, 0.6, 0.35, 0.2];
        (0..len)
            .map(|i| {
                let t = i as f32 / sample_rate.hz();
                partials
                    .iter()
                    .enumerate()
                    .map(|(h, a)| a * (TAU * frequency_hz * (h + 1) as f32 * t).sin())
                    .sum::<f32>()
                    / 3.0
            })
            .collect()
    }

    /// О2 of the offline plan, through the whole engine: a take recorded with centred
    /// windows and decided by `decode_tape` places a note change **where it was played**,
    /// for every frontend that has a window to centre — and its frames cover the take from
    /// its first instant to its last.
    ///
    /// As heard, each frontend reports the change late by half its window (pYIN: 64 ms).
    /// Drop the centring — the timestamp shift, RT-SWIPE's centred frame, or the trailing
    /// silence `Rig::take_tape` owes the tape — and this fails.
    #[test]
    fn a_centred_tape_places_a_note_change_where_it_was_played() {
        use crate::audio::dsp::melody::take_decode::{
            TapeDecode,
            decode_tape,
        };

        let sr = SampleRate(48_000);
        let step = sr.0 as usize * 6 / 10;
        let (from, to) = (196.0, 293.66);
        let target = Hz(to).to_midi(Hz::A4_STANDARD).0;
        let mut take = violin_tone(from, sr, step);
        take.extend(violin_tone(to, sr, step));
        let (step_seconds, take_seconds) = (0.6, 1.2);
        // Seconds after the step at which the decoded take first sits on the new note, and
        // the tape's first and last frame times.
        let measure = |frontend: PitchFrontend, windows: TapeWindows| {
            let mut rig = Rig::new(sr);
            rig.links.settings.lock().unwrap().resonator.frontend = frontend;
            rig.record_tape(windows);
            rig.feed(&take, sr);
            let tape = rig.take_tape(sr);
            let change = tape
                .iter()
                .zip(decode_tape(&tape, TapeDecode::Frontend))
                .find(|(_, decided)| decided.is_some_and(|(midi, _)| (midi - target).abs() < 0.5))
                .map(|(entry, _)| entry.t - step_seconds)
                .unwrap_or_else(|| panic!("{frontend:?} {windows:?} never reached the new note"));
            (change, tape.first().unwrap().t, tape.last().unwrap().t)
        };
        println!("\n=== G3->D4, seconds after the step, decoded from the tape ===");
        for (frontend, hop) in [
            (PitchFrontend::Pyin, 0.040),
            (PitchFrontend::SpectralYin, 0.016),
            (PitchFrontend::RtSwipe, 0.020),
        ] {
            let (heard, ..) = measure(frontend, TapeWindows::AsHeard);
            let (centred, first, last) = measure(frontend, TapeWindows::Centred);
            println!("  {frontend:?}: as heard {heard:+.3}  centred {centred:+.3}");
            assert!(
                centred.abs() <= hop,
                "{frontend:?}: centred frames placed the change {centred:+.3} s from the step"
            );
            assert!(
                heard >= centred + 0.010,
                "{frontend:?}: as heard ({heard:+.3}) should trail the centred tape ({centred:+.3})"
            );
            assert!(
                (0.0..hop).contains(&first) && last <= take_seconds && last > take_seconds - hop,
                "{frontend:?}: a centred tape must span the take, got {first:.3}..{last:.3} s"
            );
        }
        // The bank has no window to centre: its tape is the heard one, stamped earlier by
        // the measured delay.
        let (heard, ..) = measure(PitchFrontend::ResonatorBank, TapeWindows::AsHeard);
        let (compensated, ..) = measure(PitchFrontend::ResonatorBank, TapeWindows::Centred);
        assert!(
            (heard - compensated - BANK_TAPE_DELAY.as_secs_f64()).abs() < 1e-9,
            "bank: as heard {heard:+.3}, compensated {compensated:+.3}"
        );
    }

    #[test]
    fn centred_replay_uses_the_same_tape_at_both_display_cadences() {
        use crate::audio::test_rig::Reanalysis;

        let sr = SampleRate(44_100);
        let take = violin_tone(196.0, sr, sr.0 as usize / 2);
        for frontend in [PitchFrontend::ResonatorBank, PitchFrontend::RtSwipe] {
            let record = |display_ms| {
                let mut settings = AnalysisSettings::default();
                settings.resonator.frontend = frontend;
                settings.resonator.update_ms = display_ms;
                let Reanalysis { tape, pitches, .. } = Rig::reanalyse(&take, sr, settings);
                tape.into_iter()
                    .map(|frame| frame.t)
                    .zip(pitches)
                    .collect::<Vec<_>>()
            };
            let fast = record(8);
            assert!(fast.iter().any(|(_, pitch)| pitch.is_some()));
            assert_eq!(fast, record(80), "{frontend:?}");
        }
    }

    #[test]
    fn detector_switches_start_fresh_phrases_and_keep_the_delivery_cursor() {
        let sr = SampleRate(48_000);
        let mut rig = Rig::new(sr);
        let tone = violin_tone(440.0, sr, 24_000);
        let mut cursor = None;
        for frontend in PitchFrontend::ALL
            .into_iter()
            .chain([PitchFrontend::Pyin, PitchFrontend::ResonatorBank])
        {
            rig.links.settings.lock().unwrap().resonator.frontend = frontend;
            rig.feed(&tone, sr);
            let frames = rig.melody_since(None);
            assert!(!frames.is_empty());
            assert!(
                frames
                    .iter()
                    .all(|f| f.frontend == frontend && cursor.is_none_or(|seq| f.seq > seq))
            );
            assert!(
                frames
                    .iter()
                    .rev()
                    .take(5)
                    .all(|f| f.pitch.is_some_and(|m| (m.0 - 69.0).abs() < 0.5)),
                "{frontend:?}"
            );
            if frontend.hop_ms().is_some() {
                assert!(
                    frames[0].pitch.is_none(),
                    "window detector must not inherit the previous decoded pitch"
                );
            }
            cursor = frames.last().map(|f| f.seq);
            assert!(rig.melody_since(cursor).is_empty());
        }
    }

    #[test]
    fn fixed_hop_frontends_keep_the_same_frames_across_display_cadences() {
        let sr = SampleRate(44_100);
        let tone = violin_tone(440.0, sr, 22_050);
        for frontend in [PitchFrontend::Pyin, PitchFrontend::SpectralYin] {
            let mut outputs = Vec::new();
            for display_ms in [8, 80] {
                let mut rig = Rig::new(sr);
                {
                    let mut s = rig.links.settings.lock().unwrap();
                    s.resonator.frontend = frontend;
                    s.resonator.update_ms = display_ms;
                }
                rig.feed(&tone, sr);
                outputs.push(rig.melody_since(None));
            }
            assert_eq!(outputs[0].len(), outputs[1].len());
            for (a, b) in outputs[0].iter().zip(&outputs[1]) {
                assert_eq!(a.t, b.t);
                assert_eq!(a.raw_pitch, b.raw_pitch);
                assert_eq!(a.pitch, b.pitch);
                assert_eq!(a.reference_pitch, b.reference_pitch);
            }
        }
    }

    /// A numeric wiring oracle: every published raw FFT estimate must be the
    /// corresponding standalone detector's exact window, not the bank with a label.
    #[test]
    fn spectral_yin_publishes_the_actual_raw_estimates() {
        use crate::audio::dsp::spectral_yin;
        for sr in [SampleRate(44_100), SampleRate(48_000)] {
            let tone = violin_tone(440.0, sr, sr.samples_in(Duration::from_millis(400)));
            let mut rig = Rig::new(sr);
            rig.links.settings.lock().unwrap().resonator.frontend = PitchFrontend::SpectralYin;
            rig.feed(&tone, sr);
            let mut yin = spectral_yin::SpectralYin::new(sr);
            let mut checked = 0;
            for frame in rig.melody_since(None) {
                let end = (frame.t * sr.hz() as f64).round() as usize;
                let expected = (end >= spectral_yin::WINDOW_SAMPLES)
                    .then(|| yin.estimate(&tone[end - spectral_yin::WINDOW_SAMPLES..end]))
                    .flatten()
                    .map(|e| e.hz);
                assert_eq!(frame.raw_pitch, expected.map(|f| f.to_midi(Hz::A4_STANDARD)));
                assert_eq!(frame.reference_pitch, None);
                checked += usize::from(expected.is_some());
            }
            assert!(checked >= 10, "sr={sr:?}: {checked} voiced oracle frames");
        }
    }

    #[test]
    #[ignore = "R4 end-to-end latency measurement for the new selectable methods"]
    fn window_engine_latency_probe() {
        for sr in [SampleRate(44_100), SampleRate(48_000)] {
            for frontend in [PitchFrontend::Pyin, PitchFrontend::SpectralYin] {
                for (from, to) in [(440.0, 493.88), (440.0, 659.25), (440.0, 880.0), (196.0, 293.66)] {
                    let mut raw_times = Vec::new();
                    let mut line_times = Vec::new();
                    for phase in [0, frontend.hop_ms().unwrap() - 1] {
                        let hold = sr.samples_in(Duration::from_millis(600 + phase));
                        let mut signal = violin_tone(from, sr, hold);
                        signal.extend(violin_tone(to, sr, sr.samples_in(Duration::from_millis(600))));
                        let mut rig = Rig::new(sr);
                        rig.links.settings.lock().unwrap().resonator.frontend = frontend;
                        rig.feed(&signal, sr);
                        let frames = rig.melody_since(None);
                        let step = hold as f64 / sr.hz() as f64;
                        let target = Hz(to).to_midi(Hz::A4_STANDARD).0;
                        let first = |get: fn(&MelodyFrame) -> Option<Midi>| {
                            frames
                                .iter()
                                .find(|f| f.t > step && get(f).is_some_and(|m| (m.0 - target).abs() < 0.5))
                                .map_or(f64::INFINITY, |f| (f.t - step) * 1000.0)
                        };
                        raw_times.push(first(|f| f.raw_pitch));
                        line_times.push(first(|f| f.pitch));
                    }
                    assert!(
                        line_times.iter().all(|ms| ms.is_finite()),
                        "{frontend:?} {from}->{to} did not arrive"
                    );
                    let range = |v: &[f64]| {
                        format!(
                            "{:.2}..{:.2}",
                            v.iter().copied().fold(f64::INFINITY, f64::min),
                            v.iter().copied().fold(0.0, f64::max)
                        )
                    };
                    println!(
                        "{frontend:?} sr={} {from:.0}->{to:.0} raw={} line={}",
                        sr.0,
                        range(&raw_times),
                        range(&line_times)
                    );
                }
            }
        }
    }

    /// REGRESSION: a poisoned settings lock is a panic, not a silent fall-back to defaults.
    ///
    /// Poisoned means another thread already died holding the guard mid-write. The
    /// pipeline used to take `unwrap_or_default()` there and carry on with default
    /// settings — the app kept running, the first panic was hidden, and nothing said so.
    #[test]
    #[should_panic(expected = "PoisonError")]
    fn a_poisoned_settings_lock_panics_instead_of_using_defaults() {
        let rig = Rig::new(SampleRate(48_000));
        let settings = rig.links.settings.clone();
        thread::spawn(move || {
            let _guard = settings.lock().unwrap();
            panic!("writer dies holding the settings guard");
        })
        .join()
        .unwrap_err();
        assert!(rig.links.settings.is_poisoned());

        let mut analysis = AnalysisPipeline::new(SampleRate(48_000));
        analysis.push_samples(
            violin_tone(440.0, SampleRate(48_000), 1024),
            Instant::now(),
            &rig.links,
        );
    }

    /// DIAGNOSTIC: does the engine put notes on the line for a **real violin**, through the
    /// real wiring?
    ///
    /// [`engine_writes_a_played_note_end_to_end`] proves the wiring with a synthetic tone
    /// that starts instantly at full amplitude and never stops. A bowed string does none of
    /// that — it has an attack, a level that moves with the bow, and rests between strokes.
    /// So a staff that stays empty on the instrument is not something that test can see, and
    /// "empty" is not a report anyone can act on: it does not say whether the audio arrived,
    /// whether the bank scored it, whether the decoder rejected it, or whether the segmenter
    /// threw the note away as too short. This prints each of those, at its own boundary.
    ///
    /// Not an assertion of a number: the takes are ground truth for the *octave decision*
    /// (`testdata/README.md`), and the counts here depend on the bow. It fails only on zero
    /// — which is the one reading that means the pipeline is broken rather than picky.
    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn real_violin_through_the_whole_engine() {
        let path = format!("{}/testdata/g_open_slow_strokes.wav", env!("CARGO_MANIFEST_DIR"));
        let mut reader = hound::WavReader::open(&path).unwrap();
        let sr = SampleRate(reader.spec().sample_rate);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();

        let mut rig = Rig::new(sr);
        rig.feed(&samples, sr);

        // Only the last `MELODY_HISTORY_SECONDS` survive here — the engine's ring is a
        // bridge between two panel reads, not an archive. That is enough to answer "is
        // anything coming out at all".
        let frames = rig.melody_since(None);
        let voiced = frames.iter().filter(|f| f.pitch.is_some()).count();
        let scored = frames.iter().filter(|f| f.salience.is_some()).count();
        let line = rig.note_line();

        println!("\n=== g_open_slow_strokes through the real engine ===");
        println!("  audio fed          : {:.1} s", samples.len() as f32 / sr.hz());
        println!("  frames (last ~2 s) : {}", frames.len());
        println!("  ...scored by SWIPE′: {scored}");
        println!("  ...with a pitch    : {voiced}");
        println!("  written notes      : {}", line.history.len());
        println!("  still sounding     : {:?}", line.current.map(|n| n.midi));

        assert!(
            !frames.is_empty(),
            "the bank published nothing at all — audio never arrived"
        );
        assert!(
            voiced > 0,
            "the engine heard a violin for {:.1} s and decided no pitch, ever",
            samples.len() as f32 / sr.hz()
        );
    }

    /// REGRESSION: a played note reaches `TunerReading::note_line` through the REAL
    /// engine wiring — and is committed to the written line when it stops.
    ///
    /// The unit tests either exercise `NoteSegmenter` alone or compose the DSP modules
    /// by hand. Neither touches what this change actually rearranged: the level atomic
    /// the analysis plane writes and the bank plane reads, the onset counter crossing
    /// between them via `SharedState`, the sample clock, and `note_line` being stamped
    /// by both publish paths without one blanking the other. A wiring mistake in any of
    /// those is invisible to every other test in the suite and total to the user — the
    /// staff would simply stay empty.
    #[test]
    fn engine_writes_a_played_note_end_to_end() {
        let sr = SampleRate(48_000);
        let mut rig = Rig::new(sr);

        // Play A4 (69) long enough to clear the analysis window (the level gate cannot
        // open until the first 6144-sample window has been measured) and MIN_NOTE.
        rig.feed(&violin_tone(440.0, sr, (sr.hz() * 0.4) as usize), sr);
        let line = rig.note_line();
        assert_eq!(
            line.current.map(|n| n.midi.as_u8()),
            Some(69),
            "the engine should be holding A4; note_line = {line:?}"
        );

        // Bow off. The melody eventually goes to `None` and the release grace expires —
        // on the SAMPLE clock, which only advances because we keep feeding.
        //
        // 0.7 s, not the ~0.2 s the grace period alone would need, because the silence
        // gate is slow to close: `smoothed_level` falls at 0.88/frame, so `level` takes
        // ~500 ms to decay below `MELODY_LEVEL_GATE` after the sound has actually
        // stopped. Everything the bank invents in that window is passed through as
        // melody — see `release_ghosts_are_written_after_a_note` for what that costs.
        rig.feed(&vec![0.0f32; (sr.hz() * 0.7) as usize], sr);
        let line = rig.note_line();
        assert!(line.current.is_none(), "the note should have been released");
        assert!(
            line.history.iter().any(|n| n.midi.as_u8() == 69),
            "A4 should have been written to the line; history = {:?}",
            line.history
        );
    }

    /// REPRO: a **real** violin take through the whole engine on the RT-SWIPE frontend, at
    /// real-time cadence — the exact path the app runs, to catch a freeze/stall that the
    /// synthetic-tone test cannot. Reported live: switching to RT-SWIPE froze the pitch roll,
    /// produced a little, then stopped. A dead audio thread (a panic in `frame()` on real
    /// input, or a stall) looks exactly like that.
    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn rtswipe_real_violin_through_the_whole_engine() {
        let path = format!("{}/testdata/g_open_fast_strokes.wav", env!("CARGO_MANIFEST_DIR"));
        let mut reader = hound::WavReader::open(&path).unwrap();
        let sr = SampleRate(reader.spec().sample_rate);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();

        let mut rig = Rig::new(sr);
        rig.links.settings.lock().unwrap().resonator.frontend = PitchFrontend::RtSwipe;
        rig.feed(&samples, sr);

        let frames = rig.melody_since(None);
        let voiced = frames.iter().filter(|f| f.pitch.is_some()).count();
        println!("\n=== g_open_fast_strokes · RT-SWIPE · through the real engine ===");
        println!("  audio fed          : {:.1} s", samples.len() as f32 / sr.hz());
        println!("  frames (last ~2 s) : {}", frames.len());
        println!("  ...with a pitch    : {voiced}");
        assert!(
            !frames.is_empty(),
            "no frames — the pipeline stalled or the thread died"
        );
        assert!(voiced > 0, "RT-SWIPE decided no pitch on a real violin, ever");
    }

    /// REGRESSION: selecting an FFT frontend routes its frame through the real
    /// engine wiring to the melody line — and the bank keeps driving the display alongside it.
    ///
    /// The twin of [`engine_writes_a_played_note_end_to_end`] with one field flipped, because
    /// the setting has a whole path to travel that no dsp test sees: `push_samples` reads
    /// `resonator.frontend`, scores `RtSwipe::frame()` in parallel with the bank, hands *that*
    /// frame to `melody.update` with the RT-SWIPE β, and still publishes the bank's snapshot
    /// for the waterfall. A break anywhere on that path is invisible below `core` and total to
    /// a user who picked RT-SWIPE — the staff would stay empty while the spectrum still moved.
    #[test]
    fn engine_decodes_with_the_fft_frontends() {
        for frontend in PitchFrontend::ALL {
            let sr = SampleRate(48_000);
            let mut rig = Rig::new(sr);
            rig.links.settings.lock().unwrap().resonator.frontend = frontend;

            // Same A4 as the bank twin. RT-SWIPE reads A4 in ~9 ms, so 0.4 s is ample.
            rig.feed(&violin_tone(440.0, sr, (sr.hz() * 0.4) as usize), sr);
            let line = rig.note_line();
            assert_eq!(
                line.current.map(|n| n.midi.as_u8()),
                Some(69),
                "{frontend:?} should be holding A4; note_line = {line:?}"
            );

            // The bank runs in parallel and still feeds the display: the waterfall is the bank's
            // even while the note is RT-SWIPE's. If this is empty the parallel run is not
            // happening, i.e. picking RT-SWIPE silently killed the spectrum.
            let has_display = rig
                .links
                .shared
                .lock()
                .unwrap()
                .reading
                .as_ref()
                .is_some_and(|r| !r.resonator_spectrum.is_empty());
            assert!(
                has_display,
                "the bank stopped driving the display under {frontend:?}"
            );
        }
    }

    /// Absence is evidence from the selected detector, not permission to substitute the
    /// bank at an unrelated emission scale. This used to be hidden by Option::or.
    #[test]
    fn a_silent_alternative_frontend_does_not_decode_the_bank() {
        let sr = SampleRate(48_000);
        let mut analyzer = ResonatorAnalyzer::new(sr);
        analyzer.process_samples(&violin_tone(440.0, sr, 24_000), true);
        for frontend in PitchFrontend::ALL
            .into_iter()
            .filter(|f| *f != PitchFrontend::ResonatorBank)
        {
            let snapshot = analyzer.snapshot(true, AccidentalStyle::Sharps);
            assert!(
                snapshot.salience.is_some(),
                "the bank must offer a competing frame"
            );
            let shared = Arc::new(Mutex::new(SharedState::new()));
            publish_resonator_snapshot(
                &shared,
                snapshot,
                FrontendFrame {
                    source: None,
                    frontend,
                    gamma: 0.72,
                    raw: None,
                    tape: TapeEvidence::Same {
                        delay: Duration::ZERO,
                    },
                },
                52,
                1.0,
                0.5,
            );
            let frames = shared.lock().unwrap().melody_since(None);
            assert_eq!(frames.len(), 1);
            assert!(frames[0].pitch.is_none());
            assert!(frames[0].salience.is_none());
        }
    }

    /// REGRESSION: the roll's salience layer mirrors the **frontend that decoded the note**,
    /// on that frontend's **own grid** — not the bank's.
    ///
    /// The bug this pins: the published `MelodyFrame::salience` used to be the bank's
    /// pre-baked heat unconditionally, so with RT-SWIPE selected the layer under the line was
    /// the *bank's* evidence on the *bank's* grid — a mirror of a detector that did not make
    /// the decision. Invisible while the bank spans the whole pitch domain (both grids are
    /// then 12..108 @ 8), which is why it needs a **narrowed** bank to surface: the bank's
    /// grid then starts at MIDI 36, RT-SWIPE's still at 12, and painting one on the other
    /// lands the whole curve almost two octaves off (`ui::pianoroll::draw_heat`).
    #[test]
    fn the_salience_layer_carries_the_selected_frontends_grid_not_the_banks() {
        use crate::audio::dsp::analysis_math::{
            NOTE_BUCKET_MIN_MIDI,
            SPIRAL_BIN_COUNT,
        };
        use crate::core_types::pitch::PNote;

        for (frontend, min_midi, bps, count) in [
            (
                PitchFrontend::RtSwipe,
                NOTE_BUCKET_MIN_MIDI as f32,
                8.0,
                SPIRAL_BIN_COUNT,
            ),
            (PitchFrontend::Sieve, 36.0, 5.0, 361),
        ] {
            let sr = SampleRate(48_000);
            let mut rig = Rig::new(sr);
            {
                let mut s = rig.links.settings.lock().unwrap();
                s.resonator.frontend = frontend;
                // The narrowed bank is 36..96 at 8 bins/semitone: neither frontend's grid.
                s.resonator.min_midi = PNote::new(36).unwrap();
                s.resonator.max_midi = PNote::new(96).unwrap();
            }
            rig.feed(&violin_tone(440.0, sr, (sr.hz() * 0.4) as usize), sr);
            let salience = rig
                .melody_since(None)
                .into_iter()
                .rev()
                .find_map(|f| f.salience)
                .expect("no scored salience frame under the selected frontend");

            // Sieve reconstructs MIDI from Hz: allow 0.01 cent of round-off, while a
            // different frontend's floor differs by whole octaves.
            assert!(
                (salience.min_midi.0 - min_midi).abs() < 1e-4,
                "wrong detector's floor under {frontend:?}"
            );
            assert_eq!(
                salience.bins_per_semitone, bps,
                "wrong detector's resolution under {frontend:?}"
            );
            assert_eq!(
                salience.data.len(),
                count,
                "wrong detector's span under {frontend:?}"
            );
        }
    }

    /// REGRESSION: the melody history is published on the **audio** clock, and a
    /// consumer's cursor hands it over exactly once, in order.
    ///
    /// This is the wiring the panels' history now rests on, and like every other
    /// `core::*` test here it exists because the DSP suite cannot see it: the frames
    /// are stamped in `publish_resonator_snapshot` from the resonator pipeline's
    /// sample count, delivered through `SharedState`, and read by a cursor the panel
    /// owns. Nothing below this level touches any of that.
    ///
    /// What it pins, and why each one is a mistake somebody could actually make:
    /// - **`t` rides the sample clock, not the wall clock.** The publish is *gated* on
    ///   the wall clock, so frames land ~`update_ms` apart with real jitter; if `t`
    ///   were read off `Instant` (or inferred from `seq`), the axis would be wrong in
    ///   a way no unit test of the ring could see.
    /// - **Each frame is handed out once.** A cursor that mis-compares would either
    ///   replay frames (the roll would stutter and double its trill) or skip them.
    /// - **Two cursors are independent.** The staff's trail is the next consumer, and
    ///   a *drain* would have it steal frames from the roll.
    #[test]
    fn the_melody_history_is_published_on_the_audio_clock() {
        let sr = SampleRate(48_000);
        let mut rig = Rig::new(sr);
        rig.feed(&violin_tone(440.0, sr, (sr.hz() * 0.5) as usize), sr);

        let all = rig.melody_since(None);
        assert!(
            all.len() >= 20,
            "0.5 s at the bank's ~16 ms cadence should be ~30 frames, got {}",
            all.len()
        );

        // Ordered, unique, and strictly advancing in time — the ring's invariant, seen
        // from outside, through the real pipeline rather than a hand-built ring.
        assert!(
            all.windows(2).all(|w| w[1].seq > w[0].seq && w[1].t > w[0].t),
            "history must be strictly increasing in both seq and t"
        );

        // The audio clock is the ruler: 0.5 s of samples must read as ~0.5 s of `t`,
        // regardless of how the worker's wall-clock gate happened to space the
        // publishes. Loose bounds — the point is that it tracks the audio at all, not
        // that it is exact to the frame.
        let played = all.last().unwrap().t - all.first().unwrap().t;
        assert!(
            (0.35..=0.5).contains(&played),
            "0.5 s of audio produced {played:.3} s of history — `t` is not on the \
             sample clock"
        );

        // A cursor hands each frame over exactly once…
        let cursor = all[all.len() / 2].seq;
        let rest = rig.melody_since(Some(cursor));
        assert!(
            rest.iter().all(|f| f.seq > cursor),
            "melody_since handed back a frame the caller already had"
        );
        assert_eq!(
            rest.len(),
            all.iter().filter(|f| f.seq > cursor).count(),
            "melody_since skipped frames past the cursor"
        );
        // …and reading with one cursor must not consume the history for another: this
        // is a cursor, not a drain, precisely so a second panel can exist.
        assert_eq!(
            rig.melody_since(None).len(),
            all.len(),
            "reading with one cursor emptied the history for everyone else"
        );
    }

    /// A KNOWN BUG, pinned so it cannot be lost or silently "fixed" by accident.
    ///
    /// Every note is followed onto the written line by one or more **ghosts** — notes
    /// nobody played. Two mechanisms have to line up for it, and both are upstream of
    /// note segmentation (this test predates none of them; the move of the segmenter
    /// into the engine is what made it *visible*, not what caused it):
    ///
    /// 1. **The silence gate closes ~500 ms late.** `input_level` is the *smoothed*
    ///    level — `smoothed_level` uses alpha 0.12 falling, i.e. ×0.88 per 40 ms frame,
    ///    so after the sound stops it takes ~30 frames to fall from ~0.93 through
    ///    `MELODY_LEVEL_GATE`. That smoothing exists so the UI's level *meter* does not
    ///    flicker; the melody gate inherited it by sharing the atomic.
    /// 2. **The bank cannot be quiet.** Its column is normalized to its own max, so
    ///    once the note stops it reports whichever bins ring longest — the bottom of
    ///    the grid as the low resonators decay slowest, then noise — at full
    ///    confidence. `OctaveGate` rejects the first few frames, then its median moves
    ///    onto the garbage (~50 ms) and passes it.
    ///
    /// So for ~400 ms the gate is open, the bank is inventing pitches, and each one
    /// that holds for `MIN_NOTE_SECONDS` is written. (Measured when this test was written,
    /// on the wall-clock rig: A4 → ghosts at MIDI 16, 12, 13, 80, 76.)
    ///
    /// **The ghost depends on the bank's publish cadence**, which is a user slider
    /// (`ResonatorSettings::update_ms`, 8..80 ms). Measured on the audio-clock rig (10 ms
    /// chunks, so the cadence is `update_ms` rounded up to whole chunks): `update_ms` 8 and
    /// 10 → one ghost; 16, 20, 30, 40, 60, 80 → none. So the test pins the cadence at 10 ms
    /// explicitly. It used to get there by accident: the rig paced wall time with
    /// `thread::sleep`, and the per-chunk overhead usually pushed each 10 ms chunk past the
    /// 16 ms gate — usually, which is why it flaked under load.
    ///
    /// Tracing that dependency found the main lever upstream of the repair layer: the
    /// decoder's β was charged per *frame* (`dsp::melody::BETA_CALIBRATION_DT`), so the
    /// junk overturned the held A4 after 30 ms at 10 ms cadence and not before the gate
    /// closed at 20. Fixed; A4 now holds to ~0.51 s at every cadence. What is left
    /// (2026-09-23, ghost now MIDI **81**, was 24): the decoder moves to A5 — the partial
    /// that rings longest — and at 10 ms stays there until the gate closes, while at 20 ms
    /// it moves on to the junk after 80 ms and `OctaveGate` rejects that. Two frame-counted
    /// pieces decide it: `OctaveGate`'s 5-frame median (20 ms of rejection at 10 ms
    /// cadence, 40 at 20), and the max-product trellis, whose leap and voicing-switch costs
    /// carry `ln(1/(λ·dt))` — ~0.7 nats dearer at 10 ms than at 20, which on a near-tie is
    /// tens of ms. See the plan's «Попутные находки».
    ///
    /// **How bad this is live is not yet known**, and this test cannot say: it cuts the
    /// tone off instantly, which no instrument does. A real note decays over hundreds
    /// of ms, so the bank may keep hearing the true pitch all the way down and the two
    /// may fall together. That is a question for the instrument, not for reasoning —
    /// see the plan's handoff.
    #[test]
    fn release_ghosts_are_written_after_a_note() {
        let sr = SampleRate(48_000);
        let mut rig = Rig::new(sr);
        rig.links.settings.lock().unwrap().resonator.update_ms = 10;
        rig.feed(&violin_tone(440.0, sr, (sr.hz() * 0.4) as usize), sr);
        rig.feed(&vec![0.0f32; (sr.hz() * 0.7) as usize], sr);

        let ghosts: Vec<u8> = rig
            .note_line()
            .history
            .iter()
            .map(|n| n.midi.as_u8())
            .filter(|&m| m != 69)
            .collect();
        assert!(
            !ghosts.is_empty(),
            "no ghosts — if this is genuinely fixed, delete this test and the plan's \
             entry for it rather than loosening the assert"
        );
        println!("release ghosts after a single A4: {ghosts:?}");
    }

    /// REGRESSION: room noise must not write ghost notes.
    ///
    /// The silence gate moved out of the panels and into `publish_resonator_snapshot`
    /// with this change, so this is the test that it is still connected at all. It has
    /// to be an *absolute* level check: the bank's column is normalized to its own max,
    /// so it reports a confident-looking fundamental for near-silence, and the bank's
    /// argmax alone can never distinguish the two. Ghost notes off the noise floor are not
    /// hypothetical — they are what Phase 1.1 was reported for.
    #[test]
    fn the_silence_gate_keeps_room_noise_off_the_line() {
        let sr = SampleRate(48_000);
        let mut rig = Rig::new(sr);

        // A tone far below the gate: the bank will still find a "fundamental" in it.
        let noise: Vec<f32> = violin_tone(440.0, sr, (sr.hz() * 0.6) as usize)
            .iter()
            .map(|s| s * 0.0005)
            .collect();
        rig.feed(&noise, sr);

        let state = rig.links.shared.lock().unwrap();
        let level = rig.links.input_level();
        assert!(
            level < MELODY_LEVEL_GATE,
            "the rig must actually be below the gate"
        );
        let frames = state.melody_since(None);
        assert!(!frames.is_empty(), "the bank must actually have published");
        assert!(
            frames.iter().all(|f| f.pitch.is_none()),
            "room noise reached the melody line at level {level}"
        );
        let line = &state.reading.as_ref().unwrap().note_line;
        assert!(
            line.current.is_none() && line.history.is_empty(),
            "room noise wrote a ghost note: {line:?}"
        );
    }
}
