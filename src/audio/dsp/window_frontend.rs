//! Window-based note evidence, without a temporal pitch decoder. The engine clocks
//! these frontends at their fixed sample hops; the display cadence cannot alter them.

use super::analysis_math::slide_in;
use super::pyin::PyinFrontend;
use super::spectral_yin::{
    self,
    SpectralYin,
};
use super::swipe::SalienceFrame;
use crate::audio::sample_rate::SampleRate;
use crate::audio::types::PitchFrontend;
use crate::core_types::pitch::{
    Hz,
    Midi,
};

pub(crate) struct WindowFrontend {
    history:      Vec<f32>,
    seen:         usize,
    spectral_yin: SpectralYin,
    pyin:         PyinFrontend,
    sample_rate:  SampleRate,
}

pub(crate) struct WindowEvidence {
    pub(crate) frame: Option<SalienceFrame>,
    pub(crate) raw:   Option<Midi>,
}

impl WindowFrontend {
    pub(crate) fn new(sample_rate: SampleRate) -> Self {
        Self {
            history: vec![0.0; crate::audio::core::MAX_WINDOW_SIZE],
            seen: 0,
            spectral_yin: SpectralYin::new(sample_rate),
            pyin: PyinFrontend::new(),
            sample_rate,
        }
    }

    pub(crate) fn process_samples(&mut self, samples: &[f32]) {
        slide_in(&mut self.history, samples);
        self.seen = (self.seen + samples.len()).min(self.history.len());
    }

    pub(crate) fn frame(
        &mut self,
        frontend: PitchFrontend,
        window_size: usize,
        reference: Hz,
    ) -> WindowEvidence {
        let (frame, raw) = match frontend {
            PitchFrontend::Pyin => {
                let frame = (self.seen >= window_size)
                    .then(|| {
                        self.pyin.frame(
                            &self.history[self.history.len() - window_size..],
                            self.sample_rate,
                            reference,
                        )
                    })
                    .flatten();
                let raw = frame
                    .as_ref()
                    .and_then(SalienceFrame::argmax)
                    .map(|(m, _)| Midi(m));
                (frame, raw)
            }
            PitchFrontend::SpectralYin => {
                let estimate = (self.seen >= spectral_yin::WINDOW_SAMPLES)
                    .then(|| {
                        self.spectral_yin
                            .estimate(&self.history[self.history.len() - spectral_yin::WINDOW_SAMPLES..])
                    })
                    .flatten();
                let raw = estimate.map(|e| e.hz.to_midi(reference));
                (raw.map(point_evidence), raw)
            }
            _ => unreachable!("only window frontends have a fixed-hop evidence source"),
        };
        WindowEvidence { frame, raw }
    }
}

/// A scalar detector provides one hypothesis, not invented octave alternatives.
/// Represent its grid uncertainty by a 20-cent Gaussian on the 10-cent grid;
/// keep fine pitch only near that hypothesis. The evidence scale is swept in melody.
fn point_evidence(pitch: Midi) -> SalienceFrame {
    const MIN: f32 = 24.0;
    const BPS: f32 = 10.0;
    let fits: Vec<f32> = (0..841)
        .map(|i| {
            let midi = MIN + i as f32 / BPS;
            if (midi - pitch.0).abs() <= 0.4 {
                pitch.0
            } else {
                midi
            }
        })
        .collect();
    let curve = (0..841)
        .map(|i| {
            let distance = (MIN + i as f32 / BPS - pitch.0) / 0.2;
            (-0.5 * distance * distance).exp()
        })
        .collect();
    SalienceFrame::from_fitted_curve(curve, fits, Midi(MIN), BPS)
}
