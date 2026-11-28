//! Решение мелодической линии по записанному тейку целиком — офлайн-проход
//! (`docs/PLAN_offline_reanalysis_2026-11-27.md`, О1–О2б).
//!
//! Живая линия ([`super::MelodyTracker`]) решает кадр жадно; здесь у тейка есть будущее,
//! и тот же треллис проходится полным Витерби ([`PitchTrellis::decode_phrase`]).
//!
//! Модуль собирается только там, где у него есть потребитель: тестовый стенд
//! (`audio::test_rig`) и WAV-диагностика (`audio::wav_diagnostic`) — оба вне wasm. Запись
//! ленты ([`TapeFrame`], `MelodyTape`) остаётся в `melody` и компилируется везде: её
//! пишет общий `audio::core`. Когда второй проход появится в приложении (О4) и его
//! будет вызывать wasm-воркер, cfg на объявлении модуля и на `decode_phrase` снять.

use super::{
    NOMINAL_FRAME_DT,
    TapeFrame,
    frame_emissions,
    frame_grid,
    salience_beta,
};
use crate::audio::dsp::swipe::SalienceFrame;
use crate::audio::dsp::trellis::{
    Emissions,
    PitchGrid,
    PitchState,
    PitchTrellis,
};
use crate::audio::types::PitchFrontend;

/// The tape frame nearest to `seconds`, for reading a decoded take at another line's
/// frame times (a centred tape's frames are not the live line's).
///
/// `None` outside the tape: before its first frame or after its last by more than the
/// neighbouring frame spacing — a centred tape ends half a window before the take does,
/// and its last frame must not be stretched over that tail.
pub(crate) fn tape_index_at(tape: &[TapeFrame], seconds: f64) -> Option<usize> {
    let after = tape.partition_point(|entry| entry.t < seconds);
    match (after.checked_sub(1), (after < tape.len()).then_some(after)) {
        (Some(before), Some(after)) => {
            Some(if seconds - tape[before].t <= tape[after].t - seconds {
                before
            } else {
                after
            })
        }
        (Some(last), None) => {
            let spacing = tape[last].t - tape[last.checked_sub(1)?].t;
            (seconds - tape[last].t <= spacing / 2.0).then_some(last)
        }
        (None, Some(first)) => {
            let spacing = tape.get(first + 1)?.t - tape[first].t;
            (tape[first].t - seconds <= spacing / 2.0).then_some(first)
        }
        (None, None) => None,
    }
}

/// Evidence used by the take decoder. Each guided frontend has its own measured scale.
pub(crate) enum TapeDecode<'a> {
    Frontend,
    BankWithPyin(&'a [TapeFrame]),
    RtSwipeWithPyin(&'a [TapeFrame]),
}

// Scales swept on centred tapes (pitch_benchmark.md, О2б). Salience is
// per 16 ms; the independent pYIN likelihood ratio is per 40 ms.
const CENTRED_BANK_BETA: f32 = 60.0;
const CENTRED_BANK_PYIN_WEIGHT: f32 = 1.0;
const CENTRED_RTSWIPE_BETA: f32 = 30.0;
const CENTRED_RTSWIPE_PYIN_WEIGHT: f32 = 0.25;

/// The melody line of a whole recorded take, decided with the take's future in view.
///
/// The live line ([`super::MelodyTracker::update`]) decides each frame greedily and then patches
/// it with the repair layer; this runs the **full** Viterbi
/// ([`PitchTrellis::decode_phrase`]) with the same transition kernel and frame grid.
/// The frames after a transient can settle an attack that briefly favours the octave
/// or a real leap the greedy path pays for over a few frames. A centred salience tape
/// can also carry independent pYIN probabilities on the same audio clock.
///
/// The repair layer is **not** applied. It exists to patch a decision with no model of
/// time; a path decided over the whole phrase has no such decision left to patch. (The
/// pYIN frontend skips it live too.)
///
/// Phrases split exactly where the live decoder forgets its path: a gated frame, a
/// frontend switch, a change of grid, and a sample clock that starts over (a new stream).
/// Returns `(fractional_midi, strength)` per tape frame, `None` where unvoiced or ungated.
pub(crate) fn decode_tape(tape: &[TapeFrame], decode: TapeDecode<'_>) -> Vec<Option<(f32, f32)>> {
    match decode {
        TapeDecode::BankWithPyin(pyin) => {
            decode_tape_with_pyin(tape, CENTRED_BANK_BETA, pyin, CENTRED_BANK_PYIN_WEIGHT)
        }
        TapeDecode::RtSwipeWithPyin(pyin) => {
            decode_tape_with_pyin(tape, CENTRED_RTSWIPE_BETA, pyin, CENTRED_RTSWIPE_PYIN_WEIGHT)
        }
        TapeDecode::Frontend => decode_tape_with_beta(tape, salience_beta),
    }
}

pub(in crate::audio::dsp) fn decode_tape_with_beta(
    tape: &[TapeFrame],
    beta_for: impl Fn(PitchFrontend) -> f32,
) -> Vec<Option<(f32, f32)>> {
    decode_tape_with_emissions(tape, |entry, frame, grid, offset, dt| {
        frame_emissions(frame, grid, offset, beta_for(entry.frontend), dt)
    })
}

fn decode_tape_with_emissions(
    tape: &[TapeFrame],
    evidence_for: impl Fn(&TapeFrame, &SalienceFrame, &PitchGrid, usize, f32) -> Option<Emissions>,
) -> Vec<Option<(f32, f32)>> {
    /// A phrase in progress: its grid, each frame's (tape index, curve offset), and the
    /// evidence the trellis decodes, in step.
    struct Phrase {
        grid:     PitchGrid,
        frames:   Vec<(usize, usize)>,
        evidence: Vec<(Emissions, f32)>,
    }

    fn flush(phrase: &mut Option<Phrase>, tape: &[TapeFrame], out: &mut [Option<(f32, f32)>]) {
        let Some(Phrase {
            grid,
            frames,
            evidence,
        }) = phrase.take()
        else {
            return;
        };
        let path = PitchTrellis::decode_phrase(grid, &evidence);
        for ((index, offset), state) in frames.iter().zip(path) {
            let frame = tape[*index]
                .frame
                .as_ref()
                .expect("a phrase only holds gated-in frames");
            out[*index] = state.map(|s| frame.resolve(offset + s.0));
        }
    }

    let mut out = vec![None; tape.len()];
    let mut phrase: Option<Phrase> = None;
    // As `SalienceDecoder::last_t`: the last frame that reached the grid, gated-in or not
    // emitting, measured within a phrase only.
    let mut last_t: Option<f64> = None;
    let mut previous: Option<&TapeFrame> = None;
    for (index, entry) in tape.iter().enumerate() {
        let restarted = previous.is_some_and(|p| entry.t <= p.t || entry.frontend != p.frontend);
        previous = Some(entry);
        if restarted {
            flush(&mut phrase, tape, &mut out);
            last_t = None;
        }
        let Some(frame) = entry.frame.as_ref() else {
            flush(&mut phrase, tape, &mut out);
            last_t = None;
            continue;
        };
        let Some((grid, offset)) = frame_grid(frame) else {
            continue;
        };
        let dt = last_t
            .map(|last| (entry.t - last) as f32)
            .filter(|dt| *dt > 0.0)
            .unwrap_or(NOMINAL_FRAME_DT);
        last_t = Some(entry.t);
        if phrase
            .as_ref()
            .is_some_and(|p| p.grid.n_pitch() != grid.n_pitch())
        {
            flush(&mut phrase, tape, &mut out);
        }
        let Some(emissions) = evidence_for(entry, frame, &grid, offset, dt) else {
            continue;
        };
        let current = phrase.get_or_insert_with(|| {
            Phrase {
                grid,
                frames: Vec::new(),
                evidence: Vec::new(),
            }
        });
        current.frames.push((index, offset));
        current.evidence.push((emissions, dt));
    }
    flush(&mut phrase, tape, &mut out);
    out
}

pub(in crate::audio::dsp) fn decode_tape_with_pyin(
    tape: &[TapeFrame],
    beta: f32,
    pyin: &[TapeFrame],
    weight: f32,
) -> Vec<Option<(f32, f32)>> {
    decode_tape_with_emissions(tape, |entry, frame, grid, offset, dt| {
        let mut emissions = frame_emissions(frame, grid, offset, beta, dt)?;
        let Some(alt) = tape_index_at(pyin, entry.t).and_then(|i| pyin[i].frame.as_ref()) else {
            return Some(emissions);
        };
        let Some((alt_grid, alt_offset)) = frame_grid(alt) else {
            return Some(emissions);
        };
        let peak = (0..alt_grid.n_pitch())
            .map(|i| alt.salience_at(alt_offset + i))
            .fold(f32::NEG_INFINITY, f32::max);
        // pYIN puts candidates on three adjacent bins. The spectral grid can land
        // between those bins, so admit support within half a semitone. The uniform
        // floor leaves some likelihood to hypotheses that the longer window missed.
        let radius = (0.5 * alt.bins_per_semitone()) as isize;
        let max_state = alt_grid.n_pitch() as isize - 1;
        let floor = (alt_grid.n_pitch() as f32).recip();
        let exponent = weight * dt / 0.040;
        for i in 0..grid.n_pitch() {
            let state = PitchState(i);
            let alt_bin = alt_grid.bin_of_midi(grid.midi_of_state(state)).round() as isize;
            if !(0..=max_state).contains(&alt_bin) {
                continue;
            }
            let support = ((alt_bin - radius).max(0)..=(alt_bin + radius).min(max_state))
                .map(|j| alt.salience_at(alt_offset + j as usize))
                .fold(0.0f32, f32::max);
            let multiplier = ((support + floor) / (peak + floor)).powf(exponent);
            emissions.set_state(state, emissions.pitch_likelihoods()[i] * multiplier);
        }
        Some(emissions)
    })
}
