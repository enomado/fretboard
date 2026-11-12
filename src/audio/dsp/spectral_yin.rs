//! Spectral YIN, with the fixed 2048-sample analysis window measured in R2.
//!
//! References: de Cheveigné and Kawahara (2002), "YIN, a fundamental frequency
//! estimator for speech and music", <https://doi.org/10.1121/1.1458024>;
//! Brossier (2006), "Automatic Annotation of Musical Audio for Interactive
//! Applications", spectral-domain YIN, <https://aubio.org/phd/thesis/brossier06thesis.pdf>.
//!
//! This is the shared native/web calculation, without a temporal decoder. Callers
//! supply complete windows, oldest sample first; `None` means unvoiced, not an
//! unfilled window. Cadence and timestamps belong to the sample-clock driver.
//! Auditory weights use Terhardt's analytic outer/middle-ear response (1979).
//! External comparison oracle: aubio's YINFFT captured by the R2 WASM adapter.
//! See `docs/pitch_benchmark.md` for the formula and measured differences.

use std::sync::Arc;
use std::time::Duration;

use realfft::{
    RealFftPlanner,
    RealToComplex,
};
use rustfft::num_complex::Complex32;

use super::analysis_math::parabolic_tau;
use crate::audio::sample_rate::SampleRate;
use crate::core_types::pitch::Hz;

pub(crate) const WINDOW_SAMPLES: usize = 2048;
pub(crate) const HOP: Duration = Duration::from_millis(16);
// Fixed defaults, not corpus-fitted thresholds. The level gate is measured
// on the untapered full window, not on a callback-sized hop.
const TOLERANCE: f32 = 0.85;
const SILENCE_DBFS: f32 = -50.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SpectralYinEstimate {
    pub(crate) hz:          Hz,
    /// 1 − CMNDF at the selected lag; a periodicity measure, not a probability.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) periodicity: f32,
}

pub(crate) struct SpectralYin {
    sample_rate: SampleRate,
    taper:       Vec<f32>,
    weights:     Vec<f32>,
    fft:         Arc<dyn RealToComplex<f32>>,
    // Both FFT passes reuse these allocations; estimate allocates nothing.
    input:       Vec<f32>,
    spectrum:    Vec<Complex32>,
    scratch:     Vec<Complex32>,
    difference:  Vec<f32>,
}

impl SpectralYin {
    pub(crate) fn new(sample_rate: SampleRate) -> Self {
        assert!(sample_rate.0 > 0, "Spectral YIN needs a positive sample rate");
        let fft = RealFftPlanner::new().plan_fft_forward(WINDOW_SAMPLES);
        Self {
            sample_rate,
            // Periodic Hann (denominator N), unlike the symmetric N−1 taper
            // used by the spectral display.
            taper: (0..WINDOW_SAMPLES)
                .map(|i| {
                    let phase = (std::f64::consts::TAU * i as f64 / WINDOW_SAMPLES as f64) as f32;
                    (0.5 * (1.0 - phase.cos() as f64)) as f32
                })
                .collect(),
            weights: (0..=WINDOW_SAMPLES / 2)
                .map(|i| spectral_weight(Hz(i as f32 / WINDOW_SAMPLES as f32 * sample_rate.hz())))
                .collect(),
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            difference: vec![1.0; WINDOW_SAMPLES / 2 + 1],
            fft,
        }
    }

    /// Analyze exactly one full window. No history, padding, HMM or smoothing.
    /// The representable periods are 1..=N/2 samples; no instrument band is
    /// imposed here.
    pub(crate) fn estimate(&mut self, window: &[f32]) -> Option<SpectralYinEstimate> {
        assert_eq!(
            window.len(),
            WINDOW_SAMPLES,
            "Spectral YIN expects a complete window"
        );
        let energy = window.iter().map(|x| x * x).sum::<f32>() / WINDOW_SAMPLES as f32;
        if 10.0 * energy.log10() < SILENCE_DBFS {
            return None;
        }
        // A constant signal has no pitch. At low sample rates the auditory
        // curve suppresses DC and the Hann main lobe so strongly that FFT
        // roundoff can dominate the weighted spectrum. Reject this exact
        // degenerate input before tapering, without a fitted variance gate.
        if window.iter().all(|sample| *sample == window[0]) {
            return None;
        }
        for ((out, sample), taper) in self.input.iter_mut().zip(window).zip(&self.taper) {
            *out = sample * taper;
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch)
            .unwrap();

        // A real, even power spectrum has a real forward transform. Its real
        // part is the unnormalized circular autocorrelation. Using a second
        // forward FFT avoids an inverse normalization.
        let mut sum = 0.0;
        for (i, (bin, weight)) in self.spectrum.iter().zip(&self.weights).enumerate() {
            let power = (bin.re * bin.re + bin.im * bin.im) * weight;
            self.input[i] = power;
            if i > 0 && i < WINDOW_SAMPLES / 2 {
                self.input[WINDOW_SAMPLES - i] = power;
            }
            sum += power;
        }
        // D(tau) is defined using twice the one-sided power sum, including
        // DC and Nyquist. This fixes its scale relative to the autocorrelation.
        sum *= 2.0;
        self.fft
            .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch)
            .unwrap();

        self.difference[0] = 1.0;
        let mut cumulative = 0.0;
        let mut best = 0;
        for lag in 1..self.difference.len() {
            let delta = sum - self.spectrum[lag].re;
            cumulative += delta;
            self.difference[lag] = if cumulative != 0.0 {
                delta * (lag as f32 / cumulative)
            } else {
                1.0
            };
            if self.difference[lag] < self.difference[best] {
                best = lag;
            }
        }
        if self.difference[best] >= TOLERANCE {
            return None;
        }
        // Within-frame short-period check. Integer halving selects a discrete
        // CMNDF lag before the final parabolic refinement.
        if best <= (self.sample_rate.hz() as f64 / 1300.0).round() as usize
            && self.difference[best / 2] < TOLERANCE
        {
            best /= 2;
        }
        let period = parabolic_tau(&self.difference, best);
        (period > 0.0 && period.is_finite()).then(|| {
            SpectralYinEstimate {
                hz:          Hz(self.sample_rate.hz() / period),
                periodicity: 1.0 - self.difference[best],
            }
        })
    }
}

/// Terhardt (1979), outer/middle-ear response with f in kHz:
/// A(f) = -3.64 f^-0.8 + 6.5 exp(-0.6 (f - 3.3)^2) - 10^-3 f^4 dB.
/// DOI: 10.1016/0378-5955(79)90025-X; also printed as Eq. (1) in
/// https://www.dafx.de/paper-archive/2004/P_378.PDF (Pampalk et al.).
///
/// The input is a nonnegative, finite FFT-bin frequency. At DC the limiting
/// response is -infinity dB, hence zero weight. Retain the kernel's convention
/// of applying 10^(A/20) to power: this is a spectral weighting heuristic,
/// rather than squaring the ear's amplitude transfer. No fitted normalization
/// or high-frequency floor is added. f64 is used only during precomputation.
fn spectral_weight(hz: Hz) -> f32 {
    if hz.0 == 0.0 {
        return 0.0;
    }
    let f = f64::from(hz.0) / 1000.0;
    let db = -3.64 * f.powf(-0.8) + 6.5 * (-0.6 * (f - 3.3).powi(2)).exp() - 1e-3 * f.powi(4);
    10.0f64.powf(db / 20.0) as f32
}

#[cfg(test)]
mod tests;
