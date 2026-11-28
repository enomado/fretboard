//! The engine as the platform layers wire it, driven off a sample count instead of a device.
//!
//! One rig for tests and WAV diagnostics that need the *shipped* chain rather than a DSP module alone:
//! `core`'s wiring tests and `dsp::pitch_bench`'s melody-line benchmark. It lived inside
//! `core::tests` until the benchmark needed it too; a second copy there would be a second
//! engine that could drift from the first, which is exactly what a benchmark of "what ships"
//! must not measure.

use web_time::{
    Duration,
    Instant,
};

#[cfg(test)]
use crate::audio::core::{
    ANALYSIS_INTERVAL,
    MELODY_LEVEL_GATE,
    normalized_level,
};
use crate::audio::core::{
    AnalysisPipeline,
    PipelineLinks,
    ResonatorPipeline,
};
use crate::audio::dsp::melody::take_decode::{
    TapeDecode,
    decode_tape,
};
use crate::audio::dsp::melody::{
    MelodyTape,
    TapeFrame,
    TapeWindows,
};
use crate::audio::dsp::segmenter::{
    OFFLINE_CONTEXT_SECONDS,
    TimedNote,
    segment_tape,
};
use crate::audio::sample_rate::SampleRate;
use crate::audio::types::{
    AnalysisSettings,
    MelodyFrame,
    PitchFrontend,
};

/// Publish interval for a centred replay. With the rig's 10 ms callbacks this
/// produces the 20 ms bank/RT-SWIPE tape used in О2; window frontends set
/// their own sample hops. The input settings come from the recording, so the
/// replay chooses its interval independently of the display slider.
const TAPE_PUBLISH_INTERVAL_MS: u64 = 16;

pub(crate) struct Reanalysis {
    pub(crate) tape: Vec<TapeFrame>,
    pub(crate) pitches: Vec<Option<(f32, f32)>>,
    end: f64,
    #[cfg(test)]
    pub(crate) live_notes: Vec<TimedNote>,
}

impl Reanalysis {
    /// Written notes on the same audio clock as the decoded frames.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the written line is consumed by the benchmark until О4")
    )]
    pub(crate) fn notes(&self) -> Vec<TimedNote> {
        self.notes_with_context(OFFLINE_CONTEXT_SECONDS)
    }

    pub(crate) fn notes_with_context(&self, context_seconds: f64) -> Vec<TimedNote> {
        segment_tape(&self.tape, &self.pitches, self.end, context_seconds)
    }
}

/// Both pipelines and the links between them (shared state, settings, gain, the level
/// atomic one writes and the other reads) — what `native`/`wasm` build around a device stream.
pub(crate) struct Rig {
    pub(crate) analysis: AnalysisPipeline,
    pub(crate) resonator: ResonatorPipeline,
    pub(crate) links: PipelineLinks,
    /// The rig's clock: `start` plus the audio fed so far. Stands in for the wall
    /// clock the pipelines' cadence gates read in production.
    start: Instant,
    fed: usize,
}

impl Rig {
    /// Replay a recording on its audio clock and decode its centred tape.
    /// The bank and RT-SWIPE use a second tape of raw pYIN hypotheses as
    /// evidence in the same take decoder. Each tape uses the normal pipelines.
    pub(crate) fn reanalyse(
        samples: &[f32],
        sample_rate: SampleRate,
        mut settings: AnalysisSettings,
    ) -> Reanalysis {
        let mut rig = Self::replay_centred(samples, sample_rate, settings.clone());
        // The centred replay also publishes the ordinary live line. Read it
        // before padding with silence to finish the centred windows.
        #[cfg(test)]
        let live_notes = rig.take_timed_notes();
        let tape = rig.take_tape(sample_rate);
        drop(rig);
        let frontend = settings.resonator.frontend;
        let pitches = if matches!(frontend, PitchFrontend::ResonatorBank | PitchFrontend::RtSwipe) {
            settings.resonator.frontend = PitchFrontend::Pyin;
            let pyin = Self::centred_tape(samples, sample_rate, settings);
            let evidence = if frontend == PitchFrontend::ResonatorBank {
                TapeDecode::BankWithPyin(&pyin)
            } else {
                TapeDecode::RtSwipeWithPyin(&pyin)
            };
            decode_tape(&tape, evidence)
        } else {
            decode_tape(&tape, TapeDecode::Frontend)
        };
        Reanalysis {
            tape,
            pitches,
            end: samples.len() as f64 / f64::from(sample_rate.0),
            #[cfg(test)]
            live_notes,
        }
    }

    #[cfg(test)]
    pub(crate) fn gate_centred_tape(tape: &mut [TapeFrame], samples: &[f32], sample_rate: SampleRate) {
        let half = sample_rate.samples_in(ANALYSIS_INTERVAL / 2);
        for entry in tape {
            let at = (entry.t * sample_rate.0 as f64).round() as usize;
            let start = at.saturating_sub(half);
            let end = (at + half).min(samples.len());
            if start >= end || normalized_level(&samples[start..end]) < MELODY_LEVEL_GATE {
                entry.frame = None;
            }
        }
    }

    pub(crate) fn centred_tape(
        samples: &[f32],
        sample_rate: SampleRate,
        settings: AnalysisSettings,
    ) -> Vec<TapeFrame> {
        Self::replay_centred(samples, sample_rate, settings).take_tape(sample_rate)
    }

    fn replay_centred(samples: &[f32], sample_rate: SampleRate, mut settings: AnalysisSettings) -> Self {
        settings.resonator.update_ms = TAPE_PUBLISH_INTERVAL_MS;
        let mut rig = Self::new(sample_rate);
        *rig.links.settings.lock().unwrap() = settings;
        rig.record_tape(TapeWindows::Centred);
        rig.feed(samples, sample_rate);
        rig
    }

    pub(crate) fn new(sample_rate: SampleRate) -> Self {
        let links = PipelineLinks::new(1.0);
        links.shared.lock().unwrap().reset();
        Self {
            analysis: AnalysisPipeline::new(sample_rate),
            resonator: ResonatorPipeline::new(sample_rate),
            links,
            // After the pipelines are built: the initial analysis is due immediately;
            // the bank keeps its 16 ms head start, as it does live.
            start: Instant::now(),
            fed: 0,
        }
    }

    /// Feed both planes in [`Self::chunk`]s, as a device callback would, each stamped
    /// with the moment its last sample arrived — **audio** time, not wall time.
    ///
    /// Both pipelines gate their cadence on the clock they are handed. This rig used
    /// to pace the real one with `thread::sleep`, and a sleep only ever oversleeps:
    /// under a loaded test runner each 10 ms chunk took longer, every chunk passed
    /// the bank's 16 ms gate instead of every second one, and the frame-counted
    /// hysteresis downstream saw a different cadence — `release_ghosts_…` flaked on
    /// it (3 of 7 runs at load ~30). Stamping chunks off the sample count is the
    /// ideal capture, exactly, on any machine.
    ///
    /// The cadence that follows: the bank publishes on the first chunk at least
    /// `update_ms` after the last publish, so the default 16 ms becomes **20 ms** here —
    /// whole 10 ms chunks. A device with another buffer size gives another cadence.
    ///
    /// Chunks are cut from *this* call's samples, so a caller feeding a long take in
    /// pieces cuts the pieces on chunk boundaries to keep the cadence uniform.
    pub(crate) fn feed(&mut self, samples: &[f32], sample_rate: SampleRate) {
        for c in samples.chunks(Self::chunk(sample_rate)) {
            self.fed += c.len();
            let now = self.start + sample_rate.duration_of(self.fed);
            self.analysis.push_samples(c.iter().copied(), now, &self.links);
            self.resonator.push_samples(c.iter().copied(), now, &self.links);
        }
    }

    /// One device callback's worth of samples (10 ms) — the unit [`Self::feed`] pushes in.
    pub(crate) fn chunk(sample_rate: SampleRate) -> usize {
        sample_rate.samples_in(Duration::from_millis(10))
    }

    pub(crate) fn melody_since(&self, after: Option<u64>) -> Vec<MelodyFrame> {
        self.links.shared.lock().unwrap().melody_since(after)
    }

    /// Start keeping a frame per publish for [`crate::audio::dsp::melody::take_decode::decode_tape`]:
    /// the live decoder's own, or its centred counterpart — see [`TapeWindows`]. Call
    /// before feeding.
    pub(crate) fn record_tape(&self, windows: TapeWindows) {
        self.links.shared.lock().unwrap().melody_tape = Some(MelodyTape {
            windows,
            frames: Vec::new(),
            behind: Duration::ZERO,
        });
    }

    /// The tape recorded since [`Self::record_tape`], handed over (recording stops).
    ///
    /// Call when the take is over: a centred tape's last frame sits half a window before
    /// the last sample, so the rig first feeds that much silence — the frames it yields
    /// are the take's last, their windows running past its end exactly as the first
    /// frames' ran past its start. The live history gets those publishes too; read it
    /// before this.
    pub(crate) fn take_tape(&mut self, sample_rate: SampleRate) -> Vec<TapeFrame> {
        let behind = self
            .links
            .shared
            .lock()
            .unwrap()
            .melody_tape
            .as_ref()
            .expect("record_tape was not called before feeding")
            .behind;
        self.feed(&vec![0.0; sample_rate.samples_in(behind)], sample_rate);
        self.links
            .shared
            .lock()
            .unwrap()
            .melody_tape
            .take()
            .expect("record_tape was not called before feeding")
            .frames
    }

    #[cfg(test)]
    pub(crate) fn take_timed_notes(&self) -> Vec<TimedNote> {
        self.links.shared.lock().unwrap().segmenter.take_timed_notes()
    }

    #[cfg(test)]
    pub(crate) fn note_line(&self) -> crate::audio::types::NoteLine {
        self.links
            .shared
            .lock()
            .unwrap()
            .reading
            .as_ref()
            .map(|r| r.note_line.clone())
            .unwrap_or_default()
    }
}
