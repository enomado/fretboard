use std::collections::VecDeque;
use std::path::PathBuf;

use crate::audio::sample_rate::SampleRate;
use crate::core_types::note::AccidentalStyle;
use crate::core_types::pitch::{
    Hz,
    Midi,
    PNote,
};

// Serialize/Deserialize so the wasm DSP web worker can ship readings back to the
// main thread (postcard over postMessage). Inert on native.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct TunerReading {
    /// pYIN frequency; `Hz` keeps the worker wire representation as a bare f32.
    pub frequency_hz:          Hz,
    pub note_name:             String,
    pub cents:                 f32,
    pub clarity:               f32,
    pub spectrum:              Vec<f32>,
    pub waterfall:             Vec<Vec<f32>>,
    pub note_spectrum:         Vec<f32>,
    pub note_waterfall:        Vec<Vec<f32>>,
    pub spiral_spectrum:       Vec<f32>,
    pub spiral_waterfall:      Vec<Vec<f32>>,
    pub resonator_spectrum:    Vec<f32>,
    pub resonator_waterfall:   Vec<Vec<f32>>,
    pub resonator_note_labels: Vec<String>,
    pub note_labels:           Vec<String>,
    // The melody line is deliberately NOT on the reading: an instant sampled per UI
    // frame decimates the bank's ~16 ms frames (see `SharedState::melody_history`).
    // Panels read it as history — `AudioEngine::melody_since` → [`MelodyFrame::pitch`].
    // Nor should it be drawn from [`Self::frequency_hz`]: that is pYIN alone, pinned
    // to its analysis window and ~128 ms behind a note change (measured) — the right
    // source for the tuner and the fretboard, where a steady reading beats a prompt one.
    /// Monotonic count of detected note onsets (attacks). Consumed by the engine's
    /// own `dsp::segmenter` to split a re-bowed repeat of the same
    /// pitch instead of merging it into the held note; carried here because the two
    /// audio planes run at different cadences on different threads.
    pub onset_seq:             u64,
    /// The written line: the notes the engine has segmented out of the melody pitch,
    /// plus the one still sounding. Decided in `dsp::segmenter` at
    /// the bank's cadence on a **sample** clock — the staff panel draws this, it does
    /// not compute it.
    pub note_line:             NoteLine,
}

/// The live meter needs only the voiced measurement, without cloning its plots and history.
#[cfg(any(target_os = "android", test))]
pub(crate) struct TunerPitch {
    pub(crate) frequency_hz: Hz,
    pub(crate) note_name:    String,
    pub(crate) cents:        f32,
}

/// One finished note on the written line.
///
/// Rides the worker protocol (postcard), not the persisted settings: `PNote` put `u8` on
/// that wire where `i32` was, and both ends come from the same wasm build.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct StaffNote {
    pub midi:  PNote,
    /// Deviation from equal temperament, cents. Kept per note so a written note's
    /// intonation stays visible after it has scrolled away from the playhead.
    pub cents: f32,
}

/// What the note segmenter has decided so far.
///
/// A plain snapshot, rebuilt each bank frame and carried on [`TunerReading`]: the
/// segmenter's own state (the held note's timers, the onset it last consumed) stays
/// in the engine, because those are the things that must not be driven by a UI frame.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct NoteLine {
    /// Finished notes, oldest → newest.
    pub history: Vec<StaffNote>,
    /// The note sounding right now — drawn emphasised at the playhead, not yet
    /// written (it may still turn out to be too short to count).
    pub current: Option<StaffNote>,
}

/// One published bank frame of the melody line, exactly as the engine decided it.
///
/// The unit the melody panels read *history* in, as opposed to [`TunerReading`],
/// which is the instant. All of a pitch roll's layers ride the **same** frame, so
/// they cannot drift apart: the line, the heat under it and the salience it was
/// decoded from are aligned 1:1 by construction rather than by three `push_back`s
/// next to each other agreeing to be. That alignment is the whole job of the layers
/// under the line — they are what the line is checked against by eye, and a column
/// from a different instant would be a lie rather than a wobble.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct MelodyFrame {
    /// Delivery cursor: "have I seen this frame?".
    ///
    /// Monotonic for the life of the engine and pointedly **not** reset with the
    /// stream — a consumer holding a cursor across a device switch must never be
    /// handed a number it has already seen, or it would silently skip the new
    /// stream's first frames.
    pub seq:             u64,
    /// When it was played: seconds on the **sample clock** (`samples_seen /
    /// sample_rate`), the same clock the note segmenter's durations ride.
    ///
    /// This, and not [`Self::seq`], is the time axis. The bank's publish is gated on
    /// the *wall* clock (`last_publish.elapsed() >= update_ms`) and then fires on the
    /// first sample batch after the interval expires, so frames land ~16 ms apart
    /// **with jitter** — `seq × update_ms` would be just another wrong ruler, in the
    /// same family as counting UI frames. Unlike `seq` it restarts with the stream,
    /// because it describes the audio rather than the delivery.
    pub t:               f64,
    /// The melody line's note, or `None` for silence *or* a rejected octave slip —
    /// decided in `dsp::melody`, and deliberately the same `None` for both (see
    /// `dsp::segmenter` for why a rejected frame must read as a gap, not a change).
    pub pitch:           Option<Midi>,
    /// Selected source and its unsmoothed frame estimate, before the shared decoder.
    pub frontend:        PitchFrontend,
    pub raw_pitch:       Option<Midi>,
    /// Reserved diagnostic output, now always `None`; retained for the wire/CSV format.
    pub reference_pitch: Option<Midi>,
    /// The absolute input level the engine gated **this** frame on. Carried rather
    /// than read live so a panel fades a point by the level of the moment it is
    /// drawing, not of the moment it happens to be drawing at.
    pub level:           f32,
    /// The bank's heat column for this instant, raw: normalized to its own max, no
    /// octave decision, no silence gate. The ground truth, passed through untouched.
    pub heat:            Vec<f32>,
    /// What SWIPE′ *scored* the note from, per bin — the evidence [`Self::pitch`] was decoded
    /// from, on **its own** grid ([`SalienceHeat`]). `None` for a column with no energy at all.
    ///
    /// It mirrors whichever frontend decided the note: the bank's own salience, or RT-SWIPE's
    /// when that is the chosen detector. Those two live on *different* grids — the bank's span
    /// is a user slider, RT-SWIPE's is fixed at the app's pitch domain — so unlike the old
    /// design this no longer borrows `heat`'s grid; it carries its own, and a panel places it
    /// by that ([`SalienceHeat::min_midi`] / [`SalienceHeat::bins_per_semitone`]). Without it a
    /// narrowed bank would paint the RT-SWIPE curve at the wrong pitch.
    ///
    /// **It is not a second ground truth, and must not be offered as one.** `heat` is an
    /// independent witness — the physical spectrum, which disagreeing with the line is
    /// *information*. This curve is where the line came from, so it agrees with the line by
    /// construction: a mirror, not a witness. It answers "why did the decoder choose that",
    /// which `heat` cannot, and it answers nothing about whether the choice was right.
    ///
    /// Expect it to look *broad* and to read as a mush next to the spectrum's crisp
    /// partials. That is SWIPE′ being honest rather than the layer being broken: the h=1
    /// lobe alone spans 71 bins (~9 semitones at 8 bins/semitone), which is the same
    /// low-contrast curve that made `melody::SALIENCE_BETA` necessary in the first place.
    pub salience:        Option<SalienceHeat>,
}

/// The salience display layer of one [`MelodyFrame`]: the curve plus the grid it lives on.
///
/// The grid is not decoration — it is the difference between the RT-SWIPE curve landing on
/// its note and landing an octave off. `data[b]` is the salience at pitch `min_midi + b /
/// bins_per_semitone`; that is the *only* correct reading of it, and it is carried rather than
/// assumed because the two frontends that fill it disagree about the grid (see
/// [`MelodyFrame::salience`]).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SalienceHeat {
    /// Salience per bin, normalized for display (the same `gamma` the spectrum column gets).
    pub data:              Vec<f32>,
    /// MIDI of bin 0.
    pub min_midi:          Midi,
    /// Bins per semitone on this grid.
    pub bins_per_semitone: f32,
}

/// How much melody history the **engine** keeps for the panels, in seconds.
///
/// Short on purpose. The panels keep their own, much longer, view history; this only
/// has to bridge the gap between two of their reads, and two seconds is far more than
/// any plausible UI stall at ~240 KB per column layer. Keeping the panel's whole ~10 s
/// span here would cost 1.2 MB a layer and buy nothing: the bank parks when no panel is
/// asking, so there is never a backlog waiting to fill a freshly opened panel anyway.
///
/// Note the *per layer*: [`MelodyFrame::salience`] doubles the bill, and it is carried
/// unconditionally rather than gated on the pitch roll's toggle. That is a deliberate
/// trade and worth revisiting if it ever bites — a gate would mean the layer only starts
/// existing when switched on, so the ten seconds already on screen would be blank at the
/// moment you reach for it, which is precisely when the evidence is wanted. The obvious
/// escape (`request_resonator`'s grace-window pattern) buys the memory back at the price
/// of that blank, and the picture is worth more than 1.2 MB.
pub const MELODY_HISTORY_SECONDS: f64 = 2.0;

/// The melody line's recent past: a ring of [`MelodyFrame`]s trimmed by **time**.
///
/// One implementation, three users, deliberately — the engine's own history, the wasm
/// main thread's copy of it (the pipelines live in a worker, which can only post
/// deltas up), and the pitch roll's much longer view buffer. They keep different
/// spans, which is what [`Self::with_retention`] is for, but the rules about *what a
/// history is* — ordered, unique, self-healing across a stream restart — are written
/// once. Three hand-rolled `VecDeque`s is how the invariant below gets implemented
/// twice and forgotten the third time.
pub struct MelodyHistory {
    frames:         VecDeque<MelodyFrame>,
    retain_seconds: f64,
}

impl Default for MelodyHistory {
    /// The engine's retention — see [`MELODY_HISTORY_SECONDS`].
    fn default() -> Self {
        Self::with_retention(MELODY_HISTORY_SECONDS)
    }
}

impl MelodyHistory {
    /// A history keeping `retain_seconds` of **played audio** (not of wall time, and
    /// not a frame count).
    pub fn with_retention(retain_seconds: f64) -> Self {
        Self {
            frames: VecDeque::new(),
            retain_seconds,
        }
    }

    /// Append one frame, keeping both invariants.
    pub fn push(&mut self, frame: MelodyFrame) {
        if self
            .frames
            .back()
            .is_some_and(|old| old.frontend != frame.frontend)
        {
            self.frames.clear();
        }
        // INVARIANT: strictly increasing in `t`. A new stream builds a fresh pipeline,
        // so its sample clock restarts at zero; dropping every frame not older than
        // the incoming one therefore clears a stale stream out **by construction**,
        // with no epoch counter to keep in sync with anything. While a stream runs the
        // clock only goes forward and this pops nothing.
        while self.frames.back().is_some_and(|f| f.t >= frame.t) {
            self.frames.pop_back();
        }
        let cutoff = frame.t - self.retain_seconds;
        self.frames.push_back(frame);
        // Trimmed by TIME, never by a frame count: `ResonatorSettings::update_ms` is
        // user-adjustable over a 10× range (8..80 ms), so a ring measured in frames is
        // not a span of seconds — which is the exact mistake this history exists to
        // undo, one level up.
        while self.frames.front().is_some_and(|f| f.t < cutoff) {
            self.frames.pop_front();
        }
    }

    /// Every frame newer than `after` (all of them for `None`), oldest → newest.
    ///
    /// A **cursor**, not a drain: the caller remembers where it got to, so any number
    /// of panels can read the same history independently. A drain would mean whichever
    /// panel polled first stole the frames from the rest — and a second consumer is
    /// expected (the staff's trail is the same shape).
    pub fn since(&self, after: Option<u64>) -> Vec<MelodyFrame> {
        self.frames
            .iter()
            .filter(|f| after.is_none_or(|seq| f.seq > seq))
            .cloned()
            .collect()
    }

    /// Oldest → newest.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &MelodyFrame> + ExactSizeIterator {
        self.frames.iter()
    }

    /// The frame at the playhead.
    pub fn newest(&self) -> Option<&MelodyFrame> {
        self.frames.back()
    }

    /// The frame at the far (left) edge.
    pub fn oldest(&self) -> Option<&MelodyFrame> {
        self.frames.front()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ResonatorReading {
    pub spectrum:    Vec<f32>,
    pub waterfall:   Vec<Vec<f32>>,
    pub note_labels: Vec<String>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum AudioStatus {
    Idle,
    Listening,
    Error(String),
}

/// What the take recorder is doing right now. The UI reads this every frame; the
/// writer thread (`audio::native::imp::recorder`) is the only thing that sets it.
#[derive(Clone, Debug, PartialEq)]
pub enum RecorderStatus {
    /// This build has no recorder. The browser engine captures through Web Audio
    /// and has no filesystem to put a take on, so the control is dead rather than
    /// quietly doing nothing — a Record button that silently records nowhere is
    /// worse than one that says it cannot.
    Unsupported,
    Idle,
    /// A take is open. `dropped` is live on purpose: if the writer starts losing
    /// samples you want to know while you can still stop and redo the take, not
    /// after you have played the whole thing (see [`TakeReport::dropped`]).
    Recording {
        path:    PathBuf,
        seconds: f32,
        dropped: u64,
    },
    /// The take that just finished. Held until the next one opens, so the UI has
    /// something to report after the button goes back to idle.
    Finished(TakeReport),
    Failed(String),
}

/// The outcome of a finished take.
#[derive(Clone, Debug, PartialEq)]
pub struct TakeReport {
    pub path:        PathBuf,
    /// The rate the device actually gave us — *not* a fixed 44100. Writing what
    /// the device sent is what keeps the take equal to the signal the detector
    /// saw; resampling it to match the older takes would be processing, and the
    /// protocol in `testdata/README.md` forbids processing for exactly the reason
    /// it forbids AGC — it alters the quantity being measured.
    pub sample_rate: SampleRate,
    pub samples:     u64,
    /// Samples the input callback captured but could not hand to the recorder,
    /// because the writer had fallen behind and the ring was full.
    ///
    /// **Non-zero disqualifies the take.** The audio callback must never block,
    /// so a full ring costs a sample rather than a stall — which means a take can
    /// come out with a hole in it while looking and sounding perfectly normal.
    /// Counting is the whole defence: it turns a silent corruption into a fact
    /// you can act on. A take with a hole is not the signal the detector saw, and
    /// therefore is not evidence.
    pub dropped:     u64,
}

impl TakeReport {
    pub fn seconds(&self) -> f32 {
        self.samples as f32 / self.sample_rate.hz()
    }

    /// Whether this take can be used as ground truth. See [`Self::dropped`].
    pub fn is_evidence(&self) -> bool {
        self.dropped == 0
    }
}

/// A take sitting in the corpus directory, found by looking rather than by having
/// recorded it.
///
/// **Deliberately not a [`TakeReport`], and the missing field is the reason.** A
/// report carries `dropped`, which is what decides whether a take is evidence — and
/// `dropped` is a property of the *recording*, not of the file. A WAV with a hole in
/// it is byte-for-byte as valid as one without. So a take found on disk has no
/// verdict available, and this type has nowhere to put one: filling `dropped` with 0
/// would make every old file claim to be evidence, which is precisely the silent lie
/// the counter exists to prevent (see [`TakeReport::dropped`]).
///
/// The panel therefore shows a verdict only for takes recorded in this session, and
/// says nothing about the rest — because nothing is what it knows.
#[derive(Clone, Debug, PartialEq)]
pub struct TakeOnDisk {
    pub path:        PathBuf,
    pub sample_rate: SampleRate,
    pub samples:     u64,
}

impl TakeOnDisk {
    pub fn seconds(&self) -> f32 {
        self.samples as f32 / self.sample_rate.hz()
    }
}

/// What replay is doing right now — a recorded take being pushed back through the
/// live analysis path, so the line it produces can be looked at and marked up.
///
/// The UI reads this every frame; the replay source thread
/// (`audio::native::imp::replay`) is the only thing that sets it.
///
/// # Why replay exists at all
///
/// The engine never writes down what it decided — a take plus the current detector
/// *is* the decision, recomputed, and by today's version rather than whichever one
/// was running when the take was played. That invariant is deliberate and stays. It
/// does mean, though, that after Stop there is no line to look at: the frames are
/// gone, and the melody history keeps only the last few seconds against takes that
/// run half a minute. So "mark up what the detector did" has exactly one honest
/// implementation — play the take back through the detector and watch.
///
/// # Why it runs in real time
///
/// Both planes gate their cadence on the wall clock (`ResonatorPipeline::last_publish`,
/// `AnalysisPipeline::last_analysis`), so audio shovelled in faster than real time is
/// analysed once and never again. Replay therefore sleeps between chunks exactly as a
/// device callback would — which is not a cost so much as the point: the line it draws
/// is the line the instrument gets, latency and cadence included, because it is
/// produced by the same code driven the same way.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplayStatus {
    /// This build cannot replay. Same reason the recorder is `Unsupported` there:
    /// the browser engine has no filesystem to read a take from.
    Unsupported,
    Idle,
    /// A take is playing through the engine. `seconds` is how far in the audio has
    /// got — the position of the line being drawn, not a wall-clock stopwatch.
    Playing {
        path:          PathBuf,
        seconds:       f32,
        total_seconds: f32,
    },
    /// The take reached its end. The capture deliberately stays parked here rather
    /// than falling back to the microphone: the line just drawn is what the user is
    /// about to mark up, and a live input would keep writing frames over it.
    Finished {
        path: PathBuf,
    },
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioInputKind {
    Microphone,
    System,
    Other,
}

#[derive(Clone, Debug)]
pub struct AudioInputOption {
    pub id:    String,
    pub label: String,
    pub kind:  AudioInputKind,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct AnalysisSettings {
    pub window_size:        usize,
    pub fft_size:           usize,
    pub min_frequency:      f32,
    pub max_frequency:      f32,
    /// Эталон A4 (камертон / concert pitch) в Гц. Задаёт стандарт строя:
    /// 440 — ISO, 442/443 — многие европейские оркестры, 430 — классика,
    /// 415 — барокко. Влияет на маппинг частота↔нота во всём движке.
    ///
    /// `serde(default)` — мягкая миграция: в RON прошлых версий поля нет, и без
    /// дефолта весь снимок настроек сбросился бы. Берём 440.0 (а НЕ `f32`-ноль).
    #[serde(default = "default_concert_pitch_hz")]
    pub concert_pitch_hz:   Hz,
    pub spectrum_smoothing: usize,
    pub note_spread:        f32,
    pub spectrum_gamma:     f32,
    pub note_gamma:         f32,
    pub resonator:          ResonatorSettings,
    /// Как писать чёрные клавиши в подписях нот везде в UI: диезами (C#) или
    /// бемолями (Db). Глобальное свойство отображения — прокидывается во все
    /// генераторы подписей. `serde(default)` — старые снимки без поля грузятся
    /// как диезы (прежнее поведение подписей), а не падают на разборе.
    #[serde(default)]
    pub accidental:         AccidentalStyle,
}

/// Which frontend supplies evidence to the melody's shared decoder. The frontend owns
/// its scores/probabilities and fine pitch; `dsp::melody` owns the continuity model.
///
/// A user choice, not an internal one: both are honest, and which is better depends on the
/// instrument and register — the resonator bank has a flat 8–29 ms delay and reads intonation
/// a shade finer; RT-SWIPE halves the octave errors and is cheaper to run, at a
/// pitch-dependent delay. The corpus numbers behind that are in
/// `memory/kickstart_rtswipe_and_swiftf0_oracle.md` (track R).
///
/// The experimental sieve supplies its own scores and harmonic fits to the same trellis;
/// its C2..C8 range and measured limitations are in `docs/harmonic_sieve.md` (H6).
/// The bank keeps running in every mode for the spectrum waterfall and reassigned spiral.
/// Salience heat follows the selected frontend. This enum only redirects the note evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PitchFrontend {
    /// The resonator bank (`dsp::resonator`). The shipped detector, and the default.
    #[default]
    // Explicit migration of the removed detector's saved selection to the default.
    #[serde(alias = "PeakComb")]
    ResonatorBank,
    /// SWIPE′ over windowed FFTs (`dsp::rtswipe`).
    RtSwipe,
    /// Experimental harmonic sieve on C2..C8; shares the melody trellis.
    Sieve,
    Pyin,
    /// Spectral YIN; retain the name written by earlier desktop/Android builds.
    #[serde(alias = "YinFft")]
    SpectralYin,
}

impl PitchFrontend {
    pub const ALL: [Self; 5] = [
        Self::ResonatorBank,
        Self::RtSwipe,
        Self::Pyin,
        Self::Sieve,
        Self::SpectralYin,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::ResonatorBank => "bank",
            Self::RtSwipe => "rtswipe",
            Self::Pyin => "pyin",
            Self::Sieve => "sieve",
            Self::SpectralYin => "spectral_yin",
        }
    }

    pub fn from_key(key: &str) -> Result<Self, String> {
        Self::ALL.into_iter().find(|f| f.key() == key).ok_or_else(|| {
            format!("unknown detector {key:?}; expected bank, rtswipe, pyin, sieve or spectral_yin")
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ResonatorBank => "Resonators",
            Self::RtSwipe => "RT-SWIPE",
            Self::Pyin => "pYIN",
            Self::Sieve => "Sieve",
            Self::SpectralYin => "Spectral YIN",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::ResonatorBank => "Default · C1–C8, limited by the bank range. Per-sample bank + SWIPE′.",
            Self::RtSwipe => "Available · C1–C8. SWIPE′ over FFT windows; delay depends on pitch.",
            Self::Pyin => {
                "Experimental melody · C1–C8, limited by the analysis window. Stable on sustained notes; slow on note changes."
            }
            Self::Sieve => {
                "Experimental · C2–C8. Accurate on clean input; sensitive to noise and slower note changes."
            }
            Self::SpectralYin => {
                "Experimental · about 43 Hz at 44.1 kHz input to C8. Fixed 2048-sample window / 16 ms hop. Less reliable on clean violin and pure tones."
            }
        }
    }

    /// New window detectors have a DSP cadence independent of the display slider.
    pub(crate) fn hop_ms(self) -> Option<u64> {
        match self {
            Self::Pyin => Some(40),
            Self::SpectralYin => Some(crate::audio::dsp::spectral_yin::HOP.as_millis() as u64),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ResonatorSettings {
    pub min_midi:  PNote,
    pub max_midi:  PNote,
    pub bins:      usize,
    pub alpha:     f32,
    pub beta:      f32,
    pub gamma:     f32,
    pub history:   usize,
    pub update_ms: u64,
    pub power:     bool,
    /// Δφ instantaneous-frequency reassignment on the spiral: each bin's energy
    /// is placed at its measured true frequency (super-resolution) and a
    /// coherence gate suppresses the negative-frequency image / noise. Turning it
    /// off falls back to plain per-bin magnitude at the bin's nominal pitch — the
    /// original behaviour, kept as a safety net.
    ///
    /// `serde(default)` — soft migration: configs saved before this field existed
    /// load with reassignment on (the intended default), not `bool`'s `false`.
    #[serde(default = "default_reassign")]
    pub reassign:  bool,
    /// Which frontend decides the melody's note — see [`PitchFrontend`]. `serde(default)`
    /// loads pre-existing configs on the bank, the shipped behaviour.
    #[serde(default)]
    pub frontend:  PitchFrontend,
}

fn default_reassign() -> bool {
    true
}

/// The resonator bank's pitch span: the whole notes `lo..=hi` it has filters on. Bin
/// `i` of a bank column sits at `lo + i / bins_per_semitone`, so this is what turns a
/// heat bin's *index* into a pitch — and the bound outside which no evidence can exist.
///
/// One type for the bank itself (`dsp::resonator`) and for every panel that maps its
/// columns. It lives here rather than in `dsp::resonator` because `audio::dsp` is
/// private to the audio module (see `audio/mod.rs`) and the panels need it.
///
/// Fields are private so the invariant `lo < hi` holds by construction — see
/// [`Self::new`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BankRange {
    lo: PNote,
    hi: PNote,
}

impl BankRange {
    /// Panics unless `lo < hi`. Not a new rule — the source already keeps it:
    /// `ResonatorSettings::sanitized` holds `max ≥ min + 6`, and the engine stores only
    /// sanitized settings. The assert is the boundary guard for any other caller, and what
    /// lets every mapping below divide by [`Self::semitones`] without checking it.
    pub fn new(lo: PNote, hi: PNote) -> Self {
        assert!(lo < hi, "empty resonator bank range {lo:?}..={hi:?}");
        Self { lo, hi }
    }

    /// The lowest note the bank has a filter on — bin 0.
    pub fn lo(self) -> PNote {
        self.lo
    }

    /// The highest note the bank has a filter on — the last bin.
    pub fn hi(self) -> PNote {
        self.hi
    }

    /// How many semitones the bank spans; ≥ 1 by the constructor's invariant.
    pub fn semitones(self) -> usize {
        (self.hi.as_u8() - self.lo.as_u8()) as usize
    }

    /// [`Self::semitones`] as a float, for the painters that divide a column by it.
    pub fn span_f32(self) -> f32 {
        self.semitones() as f32
    }
}

const MIN_WINDOW_SIZE: usize = 2048;
const MAX_WINDOW_SIZE: usize = 16384;
const MIN_FFT_SIZE: usize = 4096;
const MAX_FFT_SIZE: usize = 32768;
/// Low edge of the **spectrum display's** frequency axis — the floor `min_frequency`
/// (a view setting, see `dsp::spectrum`) may be dragged down to.
///
/// Deliberately *not* `dsp::pitch::LOWEST_TRACKED_FREQUENCY`, though it carried that
/// exact name and value until the tracker's floor moved up to C1. Two different
/// questions were sharing one number by coincidence: how low the pitch tracker hunts
/// for a fundamental, and how low the user may scroll the spectrum. Only the first
/// one moved — you can still *look* at 16 Hz, there is simply no longer a YIN lag
/// search down there.
const LOWEST_DISPLAYED_FREQUENCY: f32 = 16.0;

fn default_concert_pitch_hz() -> Hz {
    Hz::A4_STANDARD
}

impl Default for AnalysisSettings {
    fn default() -> Self {
        Self {
            window_size:        6144,
            fft_size:           16384,
            min_frequency:      16.0,
            max_frequency:      2_000.0,
            concert_pitch_hz:   Hz::A4_STANDARD,
            spectrum_smoothing: 1,
            note_spread:        0.35,
            spectrum_gamma:     0.58,
            note_gamma:         0.72,
            resonator:          ResonatorSettings::default(),
            accidental:         AccidentalStyle::default(),
        }
    }
}

impl Default for ResonatorSettings {
    fn default() -> Self {
        Self {
            min_midi:  PNote::new(12).unwrap(),
            // C8. The bank IS the melody line's pitch (see `dsp::melody`), so this is
            // the ceiling on what the staff and pitch roll can hear — it has to clear
            // the violin's top (E7 = 2637 Hz), not just the guitar's. Costs
            // resonators: the bank is per-sample IIR, so the span is a direct CPU
            // dial, and it stays user-adjustable for weak devices.
            max_midi:  PNote::new(108).unwrap(),
            bins:      5,
            alpha:     1.0,
            beta:      1.0,
            gamma:     0.72,
            history:   52,
            update_ms: 16,
            power:     false,
            reassign:  true,
            frontend:  PitchFrontend::ResonatorBank,
        }
    }
}

impl AnalysisSettings {
    pub(crate) fn sanitized(mut self) -> Self {
        self.window_size = self.window_size.clamp(MIN_WINDOW_SIZE, MAX_WINDOW_SIZE);
        let min_fft_for_window = self
            .window_size
            .next_power_of_two()
            .clamp(MIN_FFT_SIZE, MAX_FFT_SIZE);
        self.fft_size = self
            .fft_size
            .max(MIN_FFT_SIZE)
            .next_power_of_two()
            .clamp(min_fft_for_window, MAX_FFT_SIZE);
        self.min_frequency = self.min_frequency.clamp(LOWEST_DISPLAYED_FREQUENCY, 1_200.0);
        self.max_frequency = self.max_frequency.clamp(120.0, 4_000.0);
        if self.max_frequency <= self.min_frequency + 40.0 {
            self.max_frequency = (self.min_frequency + 40.0).clamp(120.0, 4_000.0);
        }
        // Камертон: нижняя граница 400 Гц (чуть ниже барочного 415 — под
        // верди-строй и исторические низкие диапазоны), верхняя 466.16 (A#4).
        // Покрывает все академические стандарты (430/440/442/443/444) и не
        // даёт уехать в бессмыслицу.
        self.concert_pitch_hz = Hz(self.concert_pitch_hz.0.clamp(400.0, 466.0));
        self.spectrum_smoothing = self.spectrum_smoothing.min(4);
        self.note_spread = self.note_spread.clamp(0.15, 0.8);
        self.spectrum_gamma = self.spectrum_gamma.clamp(0.35, 1.2);
        self.note_gamma = self.note_gamma.clamp(0.35, 1.2);
        self.resonator = self.resonator.sanitized();
        self
    }
}

impl ResonatorSettings {
    /// The span these settings put the bank on. Panics on settings that were never
    /// sanitized into `min < max` — see [`BankRange::new`].
    pub fn bank_range(&self) -> BankRange {
        BankRange::new(self.min_midi, self.max_midi)
    }

    pub(crate) fn sanitized(mut self) -> Self {
        // Clamp in raw-MIDI space (the newtype has no arithmetic), keeping the
        // invariant max ≥ min + 6, then rebuild the validated `PNote`s. The
        // bounds stay inside 0..=127, so `new` can't fail here.
        let min = self.min_midi.as_u8().clamp(12, 84);
        let mut max = self.max_midi.as_u8().clamp(24, 108);
        if max <= min + 6 {
            max = (min + 6).clamp(24, 108);
        }
        self.min_midi = PNote::new(min).unwrap();
        self.max_midi = PNote::new(max).unwrap();
        self.bins = self.bins.clamp(1, 12);
        // Низ 0.001 (а не 0.05): меньшая alpha = длиннее тау = «звон» резонатора;
        // именно нижняя декада даёт слышимый/видимый отклик, верх после
        // нормализации почти неразличим.
        self.alpha = self.alpha.clamp(0.001, 12.0);
        self.beta = self.beta.clamp(0.001, 12.0);
        self.gamma = self.gamma.clamp(0.15, 2.4);
        self.history = self.history.clamp(8, 240);
        self.update_ms = self.update_ms.clamp(8, 80);
        self
    }
}

// ----------------------------------------------------------------------------
// Drone player — целевой инструмент для занятий музыкой: тянет ноту/аккорд
// непрерывно, ритмично пульсирует или арпеджирует набор нот. Состояние живёт в
// движке (источник истины); UI читает/правит/пишет его целиком, как настройки
// анализа. Синтез — нативный (см. `audio::native`), wasm держит копию инертно.
// ----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DroneMode {
    /// Все ноты набора звучат непрерывно (классический дрон/аккорд).
    Sustained,
    /// Весь набор пульсирует в такт: вкл `pulse_duty` доли удара, потом тишина.
    Pulse,
    /// Ноты набора играются по очереди (маленький арпеджиатор) на каждый удар.
    Arp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ArpPattern {
    Up,
    Down,
    UpDown,
}

/// Голос дрона — форма волны/тембр. Синтез аддитивный/субтрактивный прямо в
/// колбэке (см. `audio::native`), без сэмплов. Каждый тембр нормирован к пику
/// ≈1, чтобы громкость не прыгала при переключении; `brightness` управляет
/// яркостью верхних гармоник внутри каждого тембра.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Timbre {
    /// Чистый тон с лёгкими обертонами — исходный голос дрона (дефолт).
    #[default]
    Sine,
    /// Смычковая струна: пилообразный спектр + лёгкое вибрато.
    Violin,
    /// Орган/драубары: фундамент + октавы, тёплый, без затухания.
    Organ,
    /// Субтрактивный синт: яркая пила со «срезом» по brightness.
    Synth,
    /// Электропиано: удар с перкуссивным затуханием (как зажатая клавиша).
    EPiano,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DroneState {
    /// Набор звучащих нот. Инвариант после `sanitized`: отсортирован, без
    /// дублей, длина ≤ [`DRONE_MAX_NOTES`]. Пустой набор = тишина (валидно).
    pub notes:        Vec<PNote>,
    /// Мастер-громкость дрона, 0..=1.
    pub gain:         f32,
    /// Эталон A4 (камертон). UI держит его в синхроне с настройками анализа,
    /// чтобы дрон звучал по тому же строю, что и тюнер. Частота ноты считается
    /// в реалтайме из этого значения, поэтому смена камертона слышна сразу.
    pub reference_hz: Hz,
    pub mode:         DroneMode,
    /// Темп пульса/арпеджио в ударах в минуту (один удар = один шаг).
    pub bpm:          f32,
    /// Доля удара, в которой звук включён в режиме [`DroneMode::Pulse`], 0..=1.
    pub pulse_duty:   f32,
    /// Доля шага, в которой звучит нота в режиме [`DroneMode::Arp`], 0..=1.
    pub arp_gate:     f32,
    pub arp_pattern:  ArpPattern,
    /// Тембр: 0 = почти чистая синусоида, 1 = ярко, с обертонами.
    pub brightness:   f32,
    /// Голос/форма волны. `#[serde(default)]` — старые снимки без поля грузятся
    /// как [`Timbre::Sine`] (прежнее звучание), без падения разбора.
    #[serde(default)]
    pub timbre:       Timbre,
}

/// Потолок полифонии дрона. Держим набор компактным — это инструмент для
/// занятий (дрон/аккорд/арпеджио), а не сэмплер; заодно ограничивает сумму
/// амплитуд в реалтайм-колбэке.
pub const DRONE_MAX_NOTES: usize = 12;

impl Default for DroneState {
    fn default() -> Self {
        Self {
            // A2 — низкий, спокойный референс-дрон по умолчанию.
            notes:        vec![PNote::new(45).unwrap()],
            gain:         0.4,
            reference_hz: Hz::A4_STANDARD,
            mode:         DroneMode::Sustained,
            bpm:          80.0,
            pulse_duty:   0.5,
            arp_gate:     0.6,
            arp_pattern:  ArpPattern::Up,
            brightness:   0.4,
            timbre:       Timbre::Sine,
        }
    }
}

impl DroneState {
    pub fn sanitized(mut self) -> Self {
        // Ноты: отбрасываем дубли и сортируем (арпеджио идёт по высоте),
        // затем подрезаем до потолка полифонии.
        self.notes.sort();
        self.notes.dedup();
        self.notes.truncate(DRONE_MAX_NOTES);
        self.gain = self.gain.clamp(0.0, 1.0);
        // Камертон — те же границы, что у `AnalysisSettings` (400..466).
        self.reference_hz = Hz(self.reference_hz.0.clamp(400.0, 466.0));
        self.bpm = self.bpm.clamp(20.0, 300.0);
        self.pulse_duty = self.pulse_duty.clamp(0.05, 0.95);
        self.arp_gate = self.arp_gate.clamp(0.05, 1.0);
        self.brightness = self.brightness.clamp(0.0, 1.0);
        self
    }

    /// Переключить присутствие ноты в наборе (для тумблер-клавиатуры в UI).
    /// Сохраняет инвариант сортировки/уникальности.
    pub fn toggle_note(&mut self, note: PNote) {
        match self.notes.binary_search(&note) {
            Ok(idx) => {
                self.notes.remove(idx);
            }
            Err(idx) => {
                if self.notes.len() < DRONE_MAX_NOTES {
                    self.notes.insert(idx, note);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Existing snapshots use bare numbers for frequency and grid origin. Introducing
    /// domain types must keep both directions of that serde contract unchanged.
    #[test]
    fn reading_and_salience_keep_their_scalar_wire_fields() {
        let old_reading = serde_json::json!({
            "frequency_hz": 442.0,
            "note_name": "A4",
            "cents": 0.0,
            "clarity": 1.0,
            "spectrum": [],
            "waterfall": [],
            "note_spectrum": [],
            "note_waterfall": [],
            "spiral_spectrum": [],
            "spiral_waterfall": [],
            "resonator_spectrum": [],
            "resonator_waterfall": [],
            "resonator_note_labels": [],
            "note_labels": [],
            "onset_seq": 7,
            "note_line": { "history": [], "current": null }
        });
        let reading: TunerReading = serde_json::from_value(old_reading.clone()).unwrap();
        assert_eq!(reading.frequency_hz, Hz(442.0));
        assert_eq!(serde_json::to_value(reading).unwrap(), old_reading);

        let old_heat = serde_json::json!({
            "data": [0.25, 1.0], "min_midi": 24.0, "bins_per_semitone": 10.0
        });
        let heat: SalienceHeat = serde_json::from_value(old_heat.clone()).unwrap();
        assert_eq!(heat.min_midi, Midi(24.0));
        assert_eq!(serde_json::to_value(heat).unwrap(), old_heat);
    }

    /// A bank of one note has no span to map a bin across; `BankRange` refuses it at
    /// construction, which is what lets the painters divide by `semitones()` unchecked.
    #[test]
    #[should_panic(expected = "empty resonator bank range")]
    fn a_bank_range_of_one_note_is_refused() {
        let a4 = PNote::new(69).unwrap();
        let _ = BankRange::new(a4, a4);
    }

    /// The source of every panel's `BankRange` is sanitized settings, so sanitizing
    /// must never leave a range `BankRange::new` refuses — an inverted pair included
    /// (the two sliders are independent, and nothing stops min from passing max).
    #[test]
    fn sanitized_resonator_settings_always_make_a_bank_range() {
        for (min, max) in [(84u8, 24u8), (60, 60), (10, 11), (108, 108), (12, 108)] {
            let settings = ResonatorSettings {
                min_midi: PNote::new(min).unwrap(),
                max_midi: PNote::new(max).unwrap(),
                ..ResonatorSettings::default()
            }
            .sanitized();
            let bank = settings.bank_range();
            assert!(bank.semitones() >= 6, "{min}..{max} → {bank:?}");
        }
    }

    #[test]
    fn analysis_settings_are_sanitized() {
        let settings = AnalysisSettings {
            window_size:        500,
            fft_size:           1_000,
            min_frequency:      900.0,
            max_frequency:      920.0,
            concert_pitch_hz:   Hz(900.0),
            spectrum_smoothing: 12,
            note_spread:        0.01,
            spectrum_gamma:     0.01,
            note_gamma:         9.0,
            resonator:          ResonatorSettings {
                min_midi:  PNote::new(10).unwrap(),
                max_midi:  PNote::new(11).unwrap(),
                bins:      99,
                alpha:     0.01,
                beta:      9.0,
                gamma:     9.0,
                history:   999,
                update_ms: 1,
                power:     false,
                reassign:  true,
                frontend:  PitchFrontend::RtSwipe,
            },
            accidental:         AccidentalStyle::Sharps,
        }
        .sanitized();

        assert!(settings.window_size >= MIN_WINDOW_SIZE);
        assert!(settings.fft_size >= settings.window_size.next_power_of_two());
        assert!(settings.max_frequency > settings.min_frequency);
        assert!((400.0..=466.0).contains(&settings.concert_pitch_hz.0));
        assert!(settings.spectrum_smoothing <= 4);
        assert!((0.15..=0.8).contains(&settings.note_spread));
        assert!(settings.resonator.max_midi > settings.resonator.min_midi);
        assert!((1..=12).contains(&settings.resonator.bins));
        assert!((0.001..=12.0).contains(&settings.resonator.alpha));
        assert!((0.001..=12.0).contains(&settings.resonator.beta));
        assert!((0.15..=2.4).contains(&settings.resonator.gamma));
        assert!((8..=240).contains(&settings.resonator.history));
        assert!((8..=80).contains(&settings.resonator.update_ms));
    }

    #[test]
    fn drone_sanitized_enforces_invariants() {
        let dirty = DroneState {
            // Дубли + не по порядку + сверх потолка полифонии.
            notes:        (0..30u8).rev().map(|i| PNote::new(40 + i).unwrap()).collect(),
            gain:         5.0,
            reference_hz: Hz(1000.0),
            mode:         DroneMode::Arp,
            bpm:          5000.0,
            pulse_duty:   2.0,
            arp_gate:     -1.0,
            arp_pattern:  ArpPattern::UpDown,
            brightness:   9.0,
            timbre:       Timbre::Violin,
        };
        let clean = dirty.sanitized();
        assert!(clean.notes.len() <= DRONE_MAX_NOTES);
        assert!(clean.notes.windows(2).all(|w| w[0] < w[1]), "sorted + deduped");
        assert!((0.0..=1.0).contains(&clean.gain));
        assert!((400.0..=466.0).contains(&clean.reference_hz.0));
        assert!((20.0..=300.0).contains(&clean.bpm));
        assert!((0.05..=0.95).contains(&clean.pulse_duty));
        assert!((0.05..=1.0).contains(&clean.arp_gate));
        assert!((0.0..=1.0).contains(&clean.brightness));
    }

    #[test]
    fn drone_toggle_note_adds_and_removes_keeping_order() {
        let mut drone = DroneState {
            notes: Vec::new(),
            ..DroneState::default()
        };
        let a = PNote::new(57).unwrap();
        let b = PNote::new(45).unwrap();
        drone.toggle_note(a);
        drone.toggle_note(b);
        assert_eq!(drone.notes, vec![b, a], "kept sorted on insert");
        drone.toggle_note(a);
        assert_eq!(drone.notes, vec![b], "second toggle removes");
    }

    #[test]
    fn drone_toggle_note_respects_polyphony_cap() {
        let mut drone = DroneState {
            notes: Vec::new(),
            ..DroneState::default()
        };
        // Пытаемся набить больше потолка — лишние тихо отбрасываются.
        for midi in 36..36 + (DRONE_MAX_NOTES as u8 + 5) {
            drone.toggle_note(PNote::new(midi).unwrap());
        }
        assert_eq!(drone.notes.len(), DRONE_MAX_NOTES);
    }

    /// Камертон стал `Hz` — формат на диске обязан остаться голым числом. Литералы сняты
    /// `ron::ser::to_string` с дефолтов ДО появления типа (2026-09-22), камертон вписан
    /// недефолтный, чтобы отличать разбор от подстановки `serde(default)`.
    #[test]
    fn pre_hz_ron_snapshots_still_load() {
        let settings: AnalysisSettings = ron::from_str(
            "(window_size:6144,fft_size:16384,min_frequency:16.0,max_frequency:2000.0,\
             concert_pitch_hz:442.0,spectrum_smoothing:1,note_spread:0.35,spectrum_gamma:0.58,\
             note_gamma:0.72,resonator:(min_midi:12,max_midi:108,bins:5,alpha:1.0,beta:1.0,\
             gamma:0.72,history:52,update_ms:16,power:false,reassign:true,frontend:ResonatorBank),\
             accidental:Sharps)",
        )
        .unwrap();
        assert_eq!(settings.concert_pitch_hz, Hz(442.0));

        let drone: DroneState = ron::from_str(
            "(notes:[45],gain:0.4,reference_hz:443.0,mode:Sustained,bpm:80.0,pulse_duty:0.5,\
             arp_gate:0.6,arp_pattern:Up,brightness:0.4,timbre:Sine)",
        )
        .unwrap();
        assert_eq!(drone.reference_hz, Hz(443.0));

        // И обратно: пишем то же голое число, а не `(442.0)` newtype-обёртки.
        let ron = ron::ser::to_string(&settings).unwrap();
        assert!(ron.contains(",concert_pitch_hz:442.0,"), "{ron}");
    }

    #[test]
    fn missing_concert_pitch_in_old_ron_defaults_to_a440() {
        // Снимок до появления камертона: поля concert_pitch_hz нет. Мягкая
        // миграция должна подставить 440.0, а не уронить разбор всего снимка.
        let ron = ron::ser::to_string(&AnalysisSettings::default()).unwrap();
        let legacy = ron.replace(",concert_pitch_hz:440.0", "");
        assert!(
            !legacy.contains("concert_pitch_hz"),
            "field must be absent for the test to be meaningful"
        );

        let restored: AnalysisSettings = ron::from_str(&legacy).unwrap();
        assert_eq!(restored.concert_pitch_hz, Hz::A4_STANDARD);
    }

    #[test]
    fn legacy_yinfft_settings_load_as_spectral_yin() {
        // Literal old RON, including a nondefault tuning: migration must retain
        // the selected detector and the rest of the desktop/Android settings.
        let legacy = "(window_size:6144,fft_size:16384,min_frequency:16.0,max_frequency:2000.0,\
             concert_pitch_hz:442.0,spectrum_smoothing:1,note_spread:0.35,spectrum_gamma:0.58,\
             note_gamma:0.72,resonator:(min_midi:12,max_midi:108,bins:5,alpha:1.0,beta:1.0,\
             gamma:0.72,history:52,update_ms:16,power:false,reassign:true,frontend:YinFft),\
             accidental:Sharps)";
        let loaded: AnalysisSettings = ron::from_str(legacy).unwrap();
        assert_eq!(loaded.resonator.frontend, PitchFrontend::SpectralYin);
        assert_eq!(loaded.concert_pitch_hz, Hz(442.0));
        let saved = ron::to_string(&loaded).unwrap();
        assert!(saved.contains("frontend:SpectralYin"));
        assert!(!saved.contains("YinFft"));

        // pitch_wav's JSON settings use the same enum serde contract.
        let mut json = serde_json::to_value(&loaded).unwrap();
        json["resonator"]["frontend"] = serde_json::json!("YinFft");
        let loaded: AnalysisSettings = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.resonator.frontend, PitchFrontend::SpectralYin);
        assert_eq!(
            serde_json::to_value(loaded).unwrap()["resonator"]["frontend"],
            "SpectralYin"
        );
        assert_eq!(
            PitchFrontend::from_key("spectral_yin").unwrap(),
            PitchFrontend::SpectralYin
        );
    }

    #[test]
    fn removed_detector_settings_migrate_to_default() {
        // Literal old settings: loading must keep nondefault preferences too.
        let legacy = "(window_size:6144,fft_size:16384,min_frequency:16.0,max_frequency:2000.0,\
             concert_pitch_hz:442.0,spectrum_smoothing:1,note_spread:0.35,spectrum_gamma:0.58,\
             note_gamma:0.72,resonator:(min_midi:12,max_midi:108,bins:5,alpha:1.0,beta:1.0,\
             gamma:0.72,history:52,update_ms:80,power:false,reassign:true,frontend:PeakComb),\
             accidental:Sharps)";
        let loaded: AnalysisSettings = ron::from_str(legacy).unwrap();
        assert_eq!(loaded.resonator.frontend, PitchFrontend::default());
        assert_eq!(loaded.concert_pitch_hz, Hz(442.0));
        assert_eq!(loaded.resonator.update_ms, 80);
        let saved = ron::to_string(&loaded).unwrap();
        assert!(saved.contains("frontend:ResonatorBank"));
        assert!(!saved.contains("PeakComb"));

        let mut json = serde_json::to_value(&loaded).unwrap();
        json["resonator"]["frontend"] = serde_json::json!("PeakComb");
        let loaded: AnalysisSettings = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.resonator.frontend, PitchFrontend::default());
        assert_eq!(
            serde_json::to_value(loaded).unwrap()["resonator"]["frontend"],
            "ResonatorBank"
        );
        assert!(PitchFrontend::from_key("comb").is_err());
    }

    #[test]
    fn all_detector_settings_survive_ron_and_legacy_defaults_stay_the_bank() {
        for frontend in PitchFrontend::ALL {
            let mut settings = AnalysisSettings::default();
            settings.resonator.frontend = frontend;
            let saved = ron::to_string(&settings).unwrap();
            let loaded: AnalysisSettings = ron::from_str(&saved).unwrap();
            assert_eq!(loaded.resonator.frontend, frontend);
            if frontend == PitchFrontend::ResonatorBank {
                let legacy = saved.replace(",frontend:ResonatorBank", "");
                assert!(!legacy.contains("frontend"));
                let loaded: AnalysisSettings = ron::from_str(&legacy).unwrap();
                assert_eq!(loaded.resonator.frontend, PitchFrontend::ResonatorBank);
            }
        }
    }
}
