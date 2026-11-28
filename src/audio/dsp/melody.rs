//! Melody-line pitch: SWIPE′'s salience curve decoded by continuity, with its octave still
//! cross-checked against pYIN. This is the "marry the two sources" the pitch survey
//! recommends first, and the architecture the violin plan's Phase 1.3 called the latency
//! endgame.
//!
//! # The two stages, and which one is load-bearing
//!
//! 1. [`SalienceDecoder`] — the bank frame's whole salience curve, run through the shared
//!    online Viterbi ([`super::trellis`]). This is where the played note is decided, and it
//!    is the only stage with a model of *time*.
//! 2. The **repair layer** — [`snap_to_anchor_octave`], [`LEAP_CONFIRM_FRAMES`] and
//!    [`OctaveGate`]. Three mechanisms built to patch a per-frame argmax that had no such
//!    model. Stage 1 now supplies it by construction, so these are expected to be
//!    redundant, and the plan retires them **in one piece** — after the D and E strings are
//!    recorded, not before. The evidence today is two strings; retiring a layer on that
//!    would be this plan's own recurring mistake.
//!
//! # Why the bank leads and YIN only pins the octave
//!
//! The two sources fail in opposite directions, and each one covers the other's
//! failure exactly:
//!
//! - The **bank** (`dsp::resonator`) is a per-sample IIR filterbank, so it follows a
//!   note change in **8–29 ms** (measured, `resonator::tests::bank_latency_probe`).
//!   Its weakness is the *octave*: on a bowed string the 2nd harmonic drifts louder
//!   and quieter than the fundamental, so a per-frame harmonic score flip-flops
//!   between f0 and 2·f0 ("octave wandering", seen live in Phase 1.3).
//! - **pYIN** (`dsp::pyin`) is octave-robust but pinned to its analysis window: it
//!   cannot leave a note while the window still holds *any* trace of it, which is
//!   **128 ms** at the default 6144-sample window (measured,
//!   `pyin::tests::latency_probe` — latency tracks window length exactly). During a
//!   *sustain*, though — which is where the wandering shows — it is rock steady.
//!
//! So: take timing and fine pitch from the bank, and borrow exactly one bit from
//! pYIN — which octave. The perceptual threshold for pitch feedback is ~30–40 ms
//! (see `docs/pitch_detection_survey.md`); the bank fits inside it, YIN never can.
//!
//! # Why this is not fusion inside the HMM
//!
//! Phase 1.5 tried the other arrangement — feed the bank into the pYIN HMM as an
//! extra weighted candidate — and it was removed, in two steps, for two different
//! reasons. Both are worth keeping, because the arrangement is a tempting one.
//!
//! Off an onset it **did nothing**: the bank's candidate was capped at `BANK_WEIGHT ×
//! strength ≤ 0.5` while YIN's own candidate measures `p = 1.000`, so the bank lost
//! every frame at any signal strength, and the octave transition cost (~18 nats)
//! buried it besides. Feeding the HMM a bank reading 10 ms ahead of the window changed
//! the output by exactly zero. The bank's speed can only survive if the bank *is* the
//! pitch — which is what this module does.
//!
//! *On* an onset it did far worse than nothing, and this is the part that had gone
//! unnoticed: the attack path also dropped the trellis, so the frame was decided by
//! emissions alone, where an `ATTACK_BANK_WEIGHT` of 2.0 beat YIN's 1.000 outright.
//! pYIN simply **echoed the bank's octave** — measured: window on a clean A4, bank
//! saying A5, tracker reporting A5. So the anchor this module cross-examines was the
//! bank's own opinion coming back around, at exactly the moment the bank is least
//! reliable (the attack transient), and the HMM's continuity then held that octave
//! for the frames after it. [`MelodyTracker::pin_octave`]'s three layers are built to
//! weigh two *independent* witnesses; a mirror cannot be a witness. If you are ever
//! tempted to re-fuse, the thing to check first is not the weight — it is whether the
//! anchor is still independent evidence.

use web_time::Duration;

use super::octave_gate::OctaveGate;
use super::swipe::SalienceFrame;
use super::trellis::{
    Emissions,
    PitchGrid,
    PitchState,
    PitchTrellis,
};
use crate::audio::types::PitchFrontend;

/// Frame length assumed for the very first frame of a phrase, when there is no predecessor
/// to measure against (`ResonatorSettings::update_ms`'s default).
///
/// It is never used for anything that matters: a first frame is decided by its emissions
/// alone — the trellis has no path to weigh it against — so the kernel this builds is
/// discarded unread. Every subsequent frame measures its own `dt` off the audio clock.
const NOMINAL_FRAME_DT: f32 = 0.016;

/// How many nats of evidence one unit of SWIPE′ salience is worth — the exchange rate
/// between the observation and the transition costs in [`super::trellis`].
///
/// **This could not be inherited from pYIN, and assuming it could is a mistake worth
/// recording.** The trellis's rates carry over between channels because they describe how a
/// player's pitch moves in *time*, which no detector changes. The emission scale is the
/// opposite: pYIN's candidates are near-delta functions (a candidate measures `p = 1.000`
/// against an emission floor of 1e-9 — a contrast of **20.7 nats**), so a leap's ~9.9 nats
/// is pocket change to it. SWIPE′'s salience is a broad, low-contrast curve where the right
/// note beats junk by 0.017. Feeding *that* to a kernel calibrated against deltas priced
/// every note change out of reach: measured, the octave went 120 ms → 248 ms and a whole
/// tone 24 ms → 120 ms. The rates were right and the exchange rate was nonsense.
///
/// It is bounded from both sides, and both bounds are measured rather than argued:
///
/// - **Too low** and real notes never arrive — the leap's 9.9 nats outlasts the latency
///   budget (`segmenter::end_to_end_latency_probe`).
/// - **Too high** and the 4–6% ties buy their way through in a frame or two, which is the
///   phantom octave coming back (`swipe::real_violin_g_probe`).
///
/// The value is the sweep's, not a guess — see `beta_sweep::salience_beta_sweep`, which prints
/// both edges of the trade across the whole corpus.
///
/// Named `_BANK` because it is calibrated to the **bank's** salience scale, and that scale is
/// not shared: the bank stores a *raw* salience curve (`SalienceFrame::score` scores an
/// un-normalized column), whereas `dsp::rtswipe` divides each rung by its own `spectrum_norm`
/// before blending, so an RT-SWIPE curve is a 0..1 confidence. `exp(β·(s−s_max))` is
/// shift-invariant but **not** scale-invariant, so the two frontends need two βs — see
/// [`SALIENCE_BETA_RTSWIPE`] and `memory/emission_scale_does_not_transfer.md`.
const SALIENCE_BETA_BANK: f32 = 40.0;

/// [`SALIENCE_BETA_BANK`]'s counterpart for the RT-SWIPE frontend, whose curve is on a
/// different (already-normalized, 0..1) scale — see that constant for why one number cannot
/// serve both.
///
/// **Half the bank's, and swept the same way** — `beta_sweep::rtswipe_beta_sweep` (octave
/// edge) and `beta_sweep::rtswipe_beta_latency_sweep` (latency edge), on the violin takes.
/// It is the smallest β that reaches the full note-change latency plateau (a flat 24 ms;
/// β=10 still costs 40 ms on some intervals, β=5 costs 40–88), while the phantom octave is at
/// its achievable floor there (fast strokes 0.0 %, slow 0.4 %). The bank's own 40 is *too
/// large* on this scale — it brings the fast-strokes octave back to 3.0 %. Lower buys almost
/// nothing on the octave (the trills' ~5–6 % is the structural two-notes-in-one-column limit,
/// not β's to fix) and pays for it in latency, which is the exact trade the two sweeps price.
const SALIENCE_BETA_RTSWIPE: f32 = 20.0;

/// H6 experimental compromise from both sweeps (five real takes, four intervals, both
/// device rates). Relative to β=20 it improves the nominal low-register/octave changes
/// by 16 ms, with <0.1 pp in-band movement on either trill. It still FAILS the unchanged
/// end-to-end budget (A4->E5: 72 > 60 ms), and some step phases approach 100 ms. Lower βs
/// suppress more octave excursions on the real leap. This is an experimental scale,
/// not an accepted default; see `docs/harmonic_sieve.md` (H6).
const SALIENCE_BETA_SIEVE: f32 = 80.0;

/// The frame length both βs were swept at — `beta_sweep` steps every take at this hop — and
/// therefore the frame length a β's "nats per unit salience" is **per**.
///
/// A β is a rate of evidence, and it has to be charged per *second*, not per frame, for the
/// same reason the trellis's transitions are (`super::trellis`, module docs): the bank
/// publishes every `ResonatorSettings::update_ms`, a user slider spanning 8..80 ms. Charged
/// per frame, halving the cadence doubles the evidence the decoder hears each second, while
/// the transitions it weighs that evidence against stay put — so the slider decided how fast
/// the path gives in. Measured (2026-09-23, `core::tests::release_ghosts_…`): on a cut A4 the
/// bank's junk (MIDI 24) overturned the held note after 30 ms at 10 ms cadence and never
/// before the level gate closed at 20 ms — a ghost note written or not by a display knob.
///
/// Consecutive frames are not independent looks at the signal either: the bank's resonators
/// ring for longer than any frame, so a 10 ms frame is mostly the previous one again. Scaling
/// the exponent by `dt / BETA_CALIBRATION_DT` makes a second of the same spectrum worth the
/// same nats however it is sliced, and leaves both βs exactly as swept at this cadence.
const BETA_CALIBRATION_DT: f32 = 0.016;

/// The exchange rate for a given frontend — the one place the frontend's β is chosen, so a
/// caller passes *which frontend*, never a bare number it might pick wrong.
pub(crate) fn salience_beta(frontend: PitchFrontend) -> f32 {
    match frontend {
        PitchFrontend::ResonatorBank => SALIENCE_BETA_BANK,
        PitchFrontend::RtSwipe => SALIENCE_BETA_RTSWIPE,
        PitchFrontend::Sieve => SALIENCE_BETA_SIEVE,
        // Independent evidence scales; measured by the R4 accuracy/latency sweeps.
        PitchFrontend::Pyin => 1.0,
        PitchFrontend::SpectralYin => 20.0,
    }
}

/// SWIPE′'s salience curve, decoded into a played note by continuity rather than by argmax.
///
/// # What this fixes, and what it cannot
///
/// Phase 1.11 measured the remainder on a real violin and found it is **not** a confident
/// error — it is a tie:
///
/// ```text
/// frame 1.26s : junk 0.4006   G3 0.3833     ← 4.5% apart
/// frame 2.09s : junk 0.2990   G3 0.2819     ← 6% apart
/// ```
///
/// The right note loses to noise by 4–6%. No threshold fixes that, because there is no
/// threshold to set: the tie is in the evidence. What breaks it is time — a lone excursion
/// costs the trellis a leap (~9.9 nats) and buys back 4–6% of emission (~0.04 nats), so it
/// loses by a factor of ~225 and the path holds. It would take *seconds* of sustained junk
/// to pay that off, which is exactly the distinction wanted.
///
/// What it cannot do is invent a candidate the salience never proposed. This decodes the
/// curve; it does not improve it.
///
/// # The trap: "an octave jump is an error"
///
/// It is not, and a rule saying so would be wrong on this app's own test corpus —
/// `testdata/g_open_real_octave.wav` is the user deliberately *playing* an octave. The
/// difference between a phantom octave and a real one was never the interval: it is whether
/// the evidence **persists**. A real leap's old note goes quiet, so its emission collapses
/// and the new note pays off the leap's 9.9 nats within a frame or three (measured:
/// `trellis::leap_latency_probe`, 48 ms at this cadence). A phantom's true note never
/// leaves, so it never pays. That is a property of the path, and it needs no rule at all.
pub(crate) struct SalienceDecoder {
    /// The continuity model, and `None` until a frame says which grid to build it on.
    ///
    /// The grid cannot be known up front: the bank publishes the reassigned path on a fixed
    /// `OUTPUT_BINS_PER_SEMITONE` and the rollback path on the user's own resolution, so
    /// only a frame knows. Rebuilt — not merely reset — when that grid changes under it,
    /// because a trellis whose states meant one pitch cannot go on meaning another.
    trellis: Option<PitchTrellis>,
    /// Audio-clock timestamp of the last frame, for the `dt` the kernel is cut to.
    last_t:  Option<f64>,
    /// Salience→nats exchange rate. A field rather than a constant only so
    /// `beta_sweep::salience_beta_sweep` can measure the trade it makes; production uses
    /// [`SALIENCE_BETA_BANK`].
    beta:    f32,
}

impl Default for SalienceDecoder {
    fn default() -> Self {
        Self {
            trellis: None,
            last_t:  None,
            beta:    SALIENCE_BETA_BANK,
        }
    }
}

impl SalienceDecoder {
    /// A decoder at a chosen exchange rate — for the sweep that sets [`SALIENCE_BETA_BANK`].
    #[cfg(test)]
    fn with_beta(beta: f32) -> Self {
        Self {
            beta,
            ..Default::default()
        }
    }

    /// Adopt a new exchange rate, ending the current phrase if it actually changed.
    ///
    /// A no-op frame-to-frame within one frontend (the β is constant), so the common path
    /// pays a float compare. It moves only when the user switches frontend, and there the
    /// reset is the point: the two scales are incommensurable, so the path so far cannot carry
    /// across, and the honest thing is a phrase boundary at the switch.
    fn set_beta(&mut self, beta: f32) {
        if self.beta != beta {
            self.beta = beta;
            self.reset();
        }
    }

    /// Forget the path. Silence ends a phrase, and the next note must be judged on its own
    /// evidence rather than against a note that has already stopped.
    fn reset(&mut self) {
        if let Some(trellis) = self.trellis.as_mut() {
            trellis.reset();
        }
        self.last_t = None;
    }

    /// Decode one bank frame into `(fractional_midi, strength)`.
    ///
    /// Contract: `now_seconds` is the **audio** clock (off the sample count), and this is
    /// driven once per bank frame. Both are load-bearing — see [`super::trellis`] for why a
    /// frame length measured off the wall, or off a slider, would put a display knob back in
    /// charge of the detector.
    fn decode(&mut self, frame: &SalienceFrame, now_seconds: f64) -> Option<(f32, f32)> {
        // Grid and domain: see `frame_grid`.
        let (grid, offset) = frame_grid(frame)?;
        let dt = self
            .last_t
            .map(|last| (now_seconds - last) as f32)
            .filter(|dt| *dt > 0.0)
            .unwrap_or(NOMINAL_FRAME_DT);
        self.last_t = Some(now_seconds);

        let stale = self
            .trellis
            .as_ref()
            .is_none_or(|t| t.grid().n_pitch() != grid.n_pitch());
        if stale {
            self.trellis = Some(PitchTrellis::new(grid, dt));
        }
        let trellis = self.trellis.as_mut().unwrap();
        let emissions = frame_emissions(frame, trellis.grid(), offset, self.beta, dt)?;
        let state = trellis.step(&emissions, dt)?;
        // The decoded bin names the harmonic series; the partials say exactly where it is.
        // Re-read at the bin that *won* — which on an overruled frame is not the argmax's.
        Some(frame.resolve(offset + state.0))
    }
}

/// The trellis grid a frame is decoded on, and the curve bin of its state 0.
///
/// The trellis decodes the app's pitch domain at the frame's own resolution: resampling the
/// curve onto some other grid would blur the very peaks the decision is made from.
///
/// The domain comes from `tracked_bins`, which is C1..C8 **clamped to what this bank actually
/// reaches** — and taking it from the constants instead was a crash, not a detail.
/// `ResonatorSettings::max_midi` is a slider (a direct CPU dial), so the curve is only as long
/// as the user's bank: at the C8 default the last state lands on the curve's last bin, i.e. it
/// fitted by *exactly nothing*, and a bank ceiling of C6 had this reading 192 bins past the
/// end. That panics on the audio thread, which kills the bank worker, which empties the staff
/// and the pitch roll — the report was "вообще нот нет".
///
/// Curve bin ↔ trellis state: both grids are log-linear in MIDI at the same resolution, so
/// they differ by a constant offset — the octave the waterfall draws below the app's pitch
/// domain. This is the one arithmetic step where a slip is a silent transposition rather than
/// a crash, which is why `PitchState` is a newtype and why the offset is the *same*
/// `tracked_bins` the grid came from, rather than a second derivation that has to agree with
/// it.
///
/// `None` for a bank narrower than one bin of the domain: nothing to decode.
fn frame_grid(frame: &SalienceFrame) -> Option<(PitchGrid, usize)> {
    let bins = frame.tracked_bins()?;
    let (lo, hi) = (frame.midi_of_bin(*bins.start()), frame.midi_of_bin(*bins.end()));
    if hi <= lo {
        return None;
    }
    Some((PitchGrid::new(lo, hi, frame.bins_per_semitone()), *bins.start()))
}

/// One frame's evidence for the trellis, at exchange rate `beta` over `dt` seconds of signal.
/// `None` when nothing in the domain looks like a harmonic series at all.
///
/// Shared by the live [`SalienceDecoder`] and the take decoder ([`decode_tape`]), so the two
/// use the same conversion from a frontend frame to likelihood.
fn frame_emissions(
    frame: &SalienceFrame,
    grid: &PitchGrid,
    offset: usize,
    beta: f32,
    dt: f32,
) -> Option<Emissions> {
    // Emissions: a Gibbs link from salience to likelihood, `exp(β·(s − s_max))`.
    //
    // A salience is a *score*, not a probability, so something has to convert one into
    // the other, and the choice is not free — it sets the exchange rate between "how
    // much better does this pitch explain the spectrum" and "how much does moving there
    // cost". Get it wrong and the trellis is either deaf to real notes or blind to junk.
    //
    // Exponential, because it is the one link that uses only what SWIPE′'s scale
    // actually means. That scale is **not** the thesis's: it is normalized against a
    // 480-resonator C0..C8 column where Camacho used a narrow FFT band, so an absolute
    // salience here is an invented number and only *comparisons* are assertable (design
    // §1.4). `exp(β·s)` is shift-invariant — add a constant to the whole curve and every
    // emission ratio is unchanged — so only differences ever reach the trellis, which is
    // exactly that rule made structural. Subtracting `s_max` also pins the per-frame
    // scale at 1, so a hard bow and a soft one produce the same emissions.
    //
    // The peak's own breadth is why the link must be *sharpening* rather than linear:
    // SWIPE′'s h=1 lobe alone spans 71 bins at this grid, so the curve is a broad hump
    // and its raw values put the right note only a few percent above its neighbours.
    let mut emissions = Emissions::zeroed(grid);
    let mut max_salience = f32::NEG_INFINITY;
    for state in 0..grid.n_pitch() {
        max_salience = max_salience.max(frame.salience_at(offset + state));
    }
    if max_salience <= 0.0 && frame.unvoiced_likelihood().is_none() {
        // Nothing in C1..C8 looks like a harmonic series at all.
        return None;
    }
    // β is per `BETA_CALIBRATION_DT` of signal; this frame covers `dt` of it.
    let nats_per_salience = beta * dt / BETA_CALIBRATION_DT;
    for state in 0..grid.n_pitch() {
        let salience = frame.salience_at(offset + state);
        emissions.set_state(
            PitchState(state),
            if frame.unvoiced_likelihood().is_some() {
                // pYIN already emits probabilities. Temperature 1 at 40 ms
                // preserves its likelihood ratios; do not Gibbs-link them again.
                salience.max(1e-9).powf(beta * dt / 0.040)
            } else {
                ((salience - max_salience) * nats_per_salience).exp()
            },
        );
    }
    // Voicing is the *level gate's* job, upstream (`core::MELODY_LEVEL_GATE`) — SWIPE′'s
    // absolute scale is not a confidence and must never be thresholded as one (design
    // §1.4). Salience frontends decline the unvoiced route; probability frontends
    // explicitly supply it (pYIN's mass divided over its pitch grid).
    emissions.set_unvoiced(
        frame
            .unvoiced_likelihood()
            .map(|p| p.max(1e-9).powf(beta * dt / 0.040))
            .unwrap_or(0.0),
    );
    Some(emissions)
}

/// One published frame exactly as the melody decoder was handed it — the unit of a
/// recorded take for [`decode_tape`].
///
/// `frame` is the **gated** source: `None` where the level gate (or a missing frontend
/// frame) gave the decoder nothing, which the live decoder takes as the end of a phrase.
#[derive(Clone, Debug)]
pub(crate) struct TapeFrame {
    /// Audio-clock time **the evidence describes**. On an [`TapeWindows::AsHeard`] tape
    /// that is the publish itself, as `MelodyFrame::t`; on a [`TapeWindows::Centred`] one it
    /// is the centre of the frontend's window, earlier than the publish that carried it.
    pub(crate) t:        f64,
    pub(crate) frame:    Option<SalienceFrame>,
    pub(crate) frontend: PitchFrontend,
}

/// Where a recorded take's frames sit in time (О2 of
/// `docs/PLAN_offline_reanalysis_2026-11-27.md`).
///
/// A live frame is stamped when it is published, and its window ends there: the evidence
/// is about a moment half a window earlier, and for RT-SWIPE about a *different* moment
/// for every candidate. A take has its future on record, so the tape can carry frames that
/// describe the instant they are stamped with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TapeWindows {
    /// Exactly the frames the live decoder was handed, at their publish times. Against the
    /// live line the only variable is the decision (О1).
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the shipped WAV diagnostic records centred; О1's tape is the benchmark's"
        )
    )]
    AsHeard,
    /// Windows centred on the frame's time: pYIN and Spectral YIN are the same frames
    /// stamped half a window earlier; RT-SWIPE is scored again with every rung of its
    /// ladder centred on one instant ([`WindowAlignment::Centred`]). The resonator bank
    /// has no window to centre; its frames are stamped earlier by its measured delay
    /// (`core::BANK_TAPE_DELAY`). The sieve's delay has not been measured: as heard.
    ///
    /// [`WindowAlignment::Centred`]: crate::audio::dsp::rtswipe::WindowAlignment::Centred
    Centred,
}

/// A take being recorded for [`decode_tape`]: which frames it keeps, and the frames.
#[derive(Clone, Debug)]
pub(crate) struct MelodyTape {
    pub(crate) windows: TapeWindows,
    pub(crate) frames:  Vec<TapeFrame>,
    /// How far behind the newest sample the latest frame's instant was — the stretch at
    /// the end of a take that has been heard but has no frame yet. Zero as heard; half a
    /// window centred, which the recorder owes the tape as trailing silence
    /// (`test_rig::Rig::take_tape`), the same padding the take's first frames got from the
    /// empty history.
    pub(crate) behind:  Duration,
}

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
/// The live line ([`MelodyTracker::update`]) decides each frame greedily and then patches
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

pub(super) fn decode_tape_with_beta(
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

pub(super) fn decode_tape_with_pyin(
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

/// pYIN voiced probability below which its octave opinion is not trusted. Under it
/// the bank keeps its own octave — a guess from an unvoiced frame is worse than the
/// bank's harmonic scoring, which at least looked at the spectrum.
const YIN_OCTAVE_CONFIDENCE: f32 = 0.5;

/// How close the anchor must land to the snapped pitch, in semitones, for the snap
/// to be believed.
///
/// This is the guard that makes the snap safe when the anchor is stale *on a
/// different note*, and it is not optional. The naive snap moves the bank to
/// whichever octave sits nearest the anchor — but for ~128 ms after a leap the anchor
/// is still on the **previous** note. Snapping a fresh E5 (76) toward a stale A4 (69)
/// computes `round((69 − 76) / 12) = −1` and drags the note to E4 (64): a whole
/// octave wrong, caused entirely by trusting a stale anchor. So the snap only applies
/// when the two agree on the *pitch class*; a bigger disagreement means the anchor is
/// talking about a different note, and the bank — which is ~100 ms fresher — wins.
const OCTAVE_AGREE_SEMITONES: f32 = 1.5;

/// Consecutive bank frames of disputed octave after which the **bank** is believed
/// and the snap gives up.
///
/// [`OCTAVE_AGREE_SEMITONES`] cannot help here: an octave *leap* and an octave
/// *slip* are the same pitch class, so no single frame can tell "the player jumped to
/// A5" from "the bank crowned A4's 2nd harmonic". What separates them is **time**:
///
/// - **Slip/wandering** — the bank flip-flops between f0 and 2·f0 as the 2nd harmonic
///   drifts louder and quieter, so its disagreement is *intermittent*: any frame
///   where the bank is right resets the count, and it never runs up.
/// - **Real leap** — the bank is right and the anchor is stale, so the disagreement
///   is *unbroken* until the anchor catches up ~128 ms later.
///
/// So this threshold has to sit above the wandering timescale (1–2 frames) and below
/// the anchor's catch-up (~128 ms). At the bank's ~16 ms publish cadence, 4 frames
/// ≈ 64 ms landed between them with room on both sides.
///
/// **It was 4 until the Viterbi landed, and the reason it can now be 1 is written in the
/// paragraph above.** The upper bound never moved; the *lower* one did. This guard is sized
/// against the wandering timescale — but wandering is exactly what
/// [`SalienceDecoder`] now removes by construction, since a flip-flopping octave is a lone
/// excursion and loses to continuity by ~225×. Measured on the real violin: the bank's own
/// octave slips are 0.0% of frames on both open-G takes (`beta_sweep::salience_beta_sweep`).
/// A guard against a thing that no longer happens should sit at its floor.
///
/// The floor is 1 rather than 0 because at 0 this stops being a threshold at all: the bank
/// would win *every* dispute on its first frame, which makes [`snap_to_anchor_octave`]
/// return `bank_midi` unconditionally — dead code, taking [`YIN_OCTAVE_CONFIDENCE`] and this
/// module's whole dependency on the slow anchor with it. That is three of the four pieces
/// the plan retires **together, after the D and E strings are recorded** — on the evidence
/// of two strings it would be this plan's own recurring mistake, a number verified in one
/// condition restated as a property. At 1, an intermittent slip still resets the count and
/// the snap still corrects it, so the layer stays whole and honest until that gate opens.
///
/// Cost: an octave leap shows the old octave for ~16 ms before it is believed, down from
/// ~64 ms — which is what brings the end-to-end octave back under budget now that the
/// Viterbi holds the note too (`segmenter::end_to_end_latency_probe`: 152 ms → 104 ms).
const LEAP_CONFIRM_FRAMES: u32 = 1;

/// Pin `bank_midi` to the octave of `anchor_midi`, when the two agree on the pitch
/// class. Returns the bank's pitch unchanged when the anchor is talking about some
/// other note (i.e. it is stale mid-leap — see [`OCTAVE_AGREE_SEMITONES`]).
///
/// The fractional part always comes from the bank: the snap moves the pitch by whole
/// octaves only, so the bank's fine pitch and cents survive it exactly.
fn snap_to_anchor_octave(bank_midi: f32, anchor_midi: f32) -> f32 {
    let octaves = ((anchor_midi - bank_midi) / 12.0).round();
    let snapped = bank_midi + 12.0 * octaves;
    if (anchor_midi - snapped).abs() <= OCTAVE_AGREE_SEMITONES {
        snapped
    } else {
        bank_midi
    }
}

/// Marries the bank's fast pitch to pYIN's octave for one melody line, and is the
/// **only** place the melody line's octave is decided.
///
/// Three layers act on the octave here, in this order, each covering the previous
/// one's blind spot:
/// 1. the **bank's** own harmonic scoring (`analysis_math::resonator_fundamental`)
///    picks a fundamental over a louder overtone — upstream, its best single-frame
///    guess;
/// 2. the **snap** pins that to pYIN's octave when pYIN is confident and agrees on
///    the pitch class, with [`LEAP_CONFIRM_FRAMES`] to keep a stale anchor from
///    dragging a real leap;
/// 3. the [`OctaveGate`] rejects what is left — a lone slip on a frame where pYIN
///    had *no* opinion (unvoiced, or below [`YIN_OCTAVE_CONFIDENCE`]), which is
///    exactly when layer 2 stands down.
///
/// Stateful, because telling an octave *leap* from an octave *slip* is a question
/// about time and cannot be answered from a single frame — see
/// [`LEAP_CONFIRM_FRAMES`].
///
/// Contract: [`update`] must be driven at the **bank's** publish cadence (one call
/// per bank frame). Both the dispute counter and the gate's median are counted in
/// those frames, so this is what fixes their timescale in *seconds*. The gate used to
/// live in the panels and be driven per UI frame, which made a DSP filter's window
/// depend on the frame rate — a dropped frame quietly changed its behaviour. Calling
/// this again from the slower pYIN path would likewise double-count; that path
/// re-stamps the last computed value instead.
///
/// [`update`]: MelodyTracker::update
#[derive(Default)]
pub(crate) struct MelodyTracker {
    /// Layer 0: the salience curve decoded by continuity. Everything below it is the
    /// **repair layer** — three mechanisms built to patch a per-frame argmax that had no
    /// model of time, which is what this decoder now supplies by construction.
    ///
    /// The repair layer is therefore expected to be redundant, and the plan retires it in
    /// one piece (`snap_to_anchor_octave`, [`LEAP_CONFIRM_FRAMES`], [`OctaveGate`], and this
    /// module's whole dependency on the slow pYIN anchor). It has **not** been retired yet,
    /// deliberately: the evidence is two strings, G and A. Removing a layer on the strength
    /// of a number measured in one condition is the exact mistake this plan has already made
    /// twice — the D and E takes are the gate, and they are not recorded.
    decoder:        SalienceDecoder,
    /// Consecutive bank frames whose octave the anchor disputed. Reset by any frame
    /// the two agree on, which is what makes it read *unbroken* disagreement (a real
    /// leap) rather than *intermittent* disagreement (the bank wandering).
    octave_dispute: u32,
    /// Last-resort slip rejection, after the snap has had its say. See
    /// [`OctaveGate`].
    gate:           OctaveGate,
}

impl MelodyTracker {
    /// The played note for the melody panels (staff, pitch roll).
    ///
    /// `bank` is the resonator bank's fast fundamental `(fractional_midi, strength)`,
    /// or `None` when the bank is parked/quiet. `anchor` is pYIN's octave opinion
    /// `(fractional_midi, voiced_probability)`, or `None` when there is no reading
    /// yet.
    ///
    /// Returns `(fractional_midi, strength)` carrying the bank's timing and fine
    /// pitch, with pYIN's octave applied when pYIN is confident, agrees on the pitch
    /// class, and has not been disputed long enough to look stale. `None` for silence
    /// **or for a rejected slip** — the two are deliberately the same to the caller,
    /// because downstream a missing frame is harmless (the staff's release grace
    /// carries the held note through it) while a wrong-octave frame tears the note in
    /// two.
    ///
    /// Contract: the caller still owns the silence gate. The bank's column is
    /// normalized, so it reports *some* fundamental even for room noise — absolute
    /// input level is the real silence gate, not the presence of a value here.
    pub(crate) fn update(
        &mut self,
        frame: Option<&SalienceFrame>,
        anchor: Option<(f32, f32)>,
        now_seconds: f64,
        frontend: PitchFrontend,
    ) -> Option<(f32, f32)> {
        // The β travels with the frontend, because it is a property of that frontend's
        // salience scale (`salience_beta`). Setting it here rather than at construction is
        // what lets the user flip the toggle live: a change starts a fresh phrase, since the
        // trellis's accumulated path costs were measured against the old scale and a note
        // decided under one exchange rate cannot go on being weighed under another.
        self.decoder.set_beta(salience_beta(frontend));
        let Some(frame) = frame else {
            self.decoder.reset();
            return self.pin_and_gate(None, anchor);
        };
        let bank = self.decoder.decode(frame, now_seconds);
        if frontend == PitchFrontend::Pyin {
            // This path has already decoded pYIN's hypotheses once. Its tuner
            // output is the same evidence, not an independent octave witness;
            // neither anchor snapping nor another temporal gate belongs here.
            bank
        } else {
            self.pin_and_gate(bank, anchor)
        }
    }

    /// The **repair layer**: layers 2 and 3, on an already-decoded note.
    ///
    /// Split from [`Self::update`] so it can be driven with a pitch directly — which is how
    /// every one of its regression tests below is written, and they are the record of what
    /// these three mechanisms are *for*. When the D and E takes land and the layer is
    /// retired, this function and those tests go together, in one piece.
    fn pin_and_gate(&mut self, bank: Option<(f32, f32)>, anchor: Option<(f32, f32)>) -> Option<(f32, f32)> {
        let Some((bank_midi, strength)) = bank else {
            // Silence ends the phrase: the next note's octave is judged fresh rather
            // than against a dispute, or a median, left over from the previous one.
            self.octave_dispute = 0;
            self.gate.reset();
            return None;
        };
        let (midi, leap_confirmed) = self.pin_octave(bank_midi, anchor);
        if leap_confirmed {
            // Layer 2 has just concluded, from an unbroken run of dispute, that this
            // is a real octave leap. Layer 3 must not re-litigate it: the gate's
            // median is still sitting on the *old* octave, so left alone it would
            // reject the leap for another few frames out of pure inertia — a second
            // conservatism tax on a decision already paid for. A confirmed leap is a
            // new phrase as far as the gate is concerned.
            self.gate.reset();
        }
        // Layer 3: whatever the snap could not settle. A no-op when the anchor was
        // confident — the series is already clean, so nothing sits off the median.
        self.gate.accept(midi).map(|midi| (midi, strength))
    }

    /// Layers 1–2: the bank's own octave, pinned to the anchor's when that is worth
    /// believing. Split out so [`update`] reads as the three layers it is.
    ///
    /// Returns the pitch, and whether *this* frame is the one that first believed a
    /// leap — the transition, not the state, so the caller resets the gate once
    /// rather than holding it open for the whole stale-anchor window.
    ///
    /// [`update`]: MelodyTracker::update
    fn pin_octave(&mut self, bank_midi: f32, anchor: Option<(f32, f32)>) -> (f32, bool) {
        // No anchor, or pYIN is not voiced enough for its octave to be worth taking.
        let confident = anchor.filter(|(_, clarity)| *clarity >= YIN_OCTAVE_CONFIDENCE);
        let Some((anchor_midi, _)) = confident else {
            self.octave_dispute = 0;
            return (bank_midi, false);
        };

        let snapped = snap_to_anchor_octave(bank_midi, anchor_midi);
        if (snapped - bank_midi).abs() < 0.5 {
            // The anchor agrees with the bank's own octave (or declined to move it):
            // nothing is in dispute.
            self.octave_dispute = 0;
            return (snapped, false);
        }

        // The anchor wants to move the bank a whole octave. Believe it only while the
        // dispute is short — an unbroken run means the bank is holding a new octave
        // the anchor has not caught up to yet, i.e. a real leap.
        self.octave_dispute += 1;
        if self.octave_dispute > LEAP_CONFIRM_FRAMES {
            (bank_midi, self.octave_dispute == LEAP_CONFIRM_FRAMES + 1)
        } else {
            (snapped, false)
        }
    }
}

/// The sweep that sets [`SALIENCE_BETA_BANK`], on the real violin.
///
/// [`SALIENCE_BETA_BANK`] is a single number that trades two properties against each other, and
/// neither of them can be reasoned out — they are both facts about a bowed string. So the
/// sweep drives the **whole corpus** through the production decoder at each candidate rate
/// and prints both edges at once:
///
/// - the phantom octave and the low-register junk, which want β *small* (continuity wins);
/// - the note-change latency, which wants β *large* (evidence wins).
///
/// Built on this app's own recurring lesson: a constant verified in one condition is not a
/// property. So the value is read off the corpus at both edges rather than argued for — see
/// `testdata/README.md` for what each take does and does not prove.
#[cfg(test)]
mod beta_sweep {
    use super::*;
    use crate::audio::dsp::resonator::ResonatorAnalyzer;
    use crate::audio::dsp::rtswipe::RtSwipe;
    use crate::audio::dsp::sieve::HarmonicSieve;
    use crate::audio::sample_rate::SampleRate;
    use crate::core_types::note::AccidentalStyle;
    use crate::core_types::pitch::Hz;

    /// The candidate exchange rates. Spans three orders of magnitude because the honest
    /// prior on this number was "nobody knows" — pYIN's implied rate (its emissions are
    /// deltas) is effectively infinite, and the linear link is β = 1.
    const CANDIDATES: [f32; 7] = [1.0, 5.0, 10.0, 20.0, 40.0, 80.0, 200.0];

    fn window_betas(frontend: PitchFrontend) -> Vec<f32> {
        if frontend == PitchFrontend::Pyin {
            vec![0.25, 0.5, 1.0, 2.0, 4.0]
        } else {
            CANDIDATES.to_vec()
        }
    }

    #[test]
    fn pyin_hypotheses_use_one_decoder_and_never_their_own_anchor() {
        use crate::audio::dsp::pyin::{
            PitchTracker,
            PyinFrontend,
        };
        for sr in [SampleRate(44_100), SampleRate(48_000)] {
            let source = PyinFrontend::new();
            let mut original = PitchTracker::new();
            let mut melody = MelodyTracker::default();
            let mut checked = 0;
            for (i, hz) in [440.0, 440.0, 440.0, 880.0, 880.0, 880.0, 493.88, 493.88, 493.88]
                .into_iter()
                .enumerate()
            {
                let window = violin_tone(hz, sr, 6144);
                let expected = original
                    .process(&window, sr)
                    .map(|p| p.0.to_midi(Hz::A4_STANDARD).0);
                let frame = source.frame(&window, sr, Hz::A4_STANDARD);
                // Deliberately contradictory and maximally confident. Self-evidence
                // cannot corroborate an octave, even when the tuner disagrees.
                let result = melody
                    .update(
                        frame.as_ref(),
                        Some((57.0, 1.0)),
                        (i + 1) as f64 * 0.04,
                        PitchFrontend::Pyin,
                    )
                    .map(|p| p.0);
                assert_eq!(
                    result, expected,
                    "pYIN changed under the common decoder at {sr:?}, frame {i}"
                );
                checked += usize::from(result.is_some());
            }
            assert_eq!(checked, 9);
        }
    }

    /// R4: independently measure the accuracy edge for every new emission scale.
    /// All βs see identical evidence; no constants are fitted to an individual take.
    #[test]
    #[ignore = "measurement on the five real violin WAVs"]
    fn window_beta_accuracy_sweep() {
        use crate::audio::dsp::window_frontend::WindowFrontend;
        for frontend in [PitchFrontend::Pyin, PitchFrontend::SpectralYin] {
            let betas = window_betas(frontend);
            for Take {
                name,
                lo,
                hi,
                must_remain,
            } in TAKES
            {
                let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
                let mut reader = hound::WavReader::open(path).unwrap();
                let sr = SampleRate(reader.spec().sample_rate);
                let samples: Vec<f32> = reader
                    .samples::<i16>()
                    .map(|s| s.unwrap() as f32 / 32768.0)
                    .collect();
                let mut source = WindowFrontend::new(sr);
                let mut decoders: Vec<_> = betas.iter().map(|b| SalienceDecoder::with_beta(*b)).collect();
                let mut outputs = vec![Vec::new(); betas.len()];
                let hop = sr.samples_in(std::time::Duration::from_millis(frontend.hop_ms().unwrap()));
                for (index, chunk) in samples.chunks_exact(hop).enumerate() {
                    source.process_samples(chunk);
                    let now = ((index + 1) * hop) as f64 / sr.hz() as f64;
                    let evidence = source.frame(frontend, 6144, Hz::A4_STANDARD);
                    for (decoder, output) in decoders.iter_mut().zip(&mut outputs) {
                        let pitch = evidence.frame.as_ref().and_then(|f| decoder.decode(f, now));
                        if evidence.frame.is_none() {
                            decoder.reset();
                        }
                        if now >= 1.0 {
                            output.push(pitch.map(|p| p.0));
                        }
                    }
                }
                println!("\n{frontend:?} {name} truth={lo}..={hi}");
                for (beta, output) in betas.iter().zip(&outputs) {
                    assert!(!output.is_empty());
                    let (inside, octave) = tally(output, lo..=hi);
                    print!(
                        "beta {beta:<5} in {inside:.4}% octave {octave:.4}% voiced={}/{}",
                        output.iter().flatten().count(),
                        output.len()
                    );
                    for MustRemain { label, midi } in must_remain {
                        print!(" {label} {:.4}%", on_note(output, *midi));
                    }
                    println!();
                }
            }
        }
    }

    #[test]
    #[ignore = "R4 emission latency sweep, both device rates and all hop phases"]
    fn window_beta_latency_sweep() {
        use crate::audio::dsp::window_frontend::WindowFrontend;
        for frontend in [PitchFrontend::Pyin, PitchFrontend::SpectralYin] {
            let hop_ms = frontend.hop_ms().unwrap();
            for sr in [SampleRate(44_100), SampleRate(48_000)] {
                let hop = sr.samples_in(std::time::Duration::from_millis(hop_ms));
                println!("\n{frontend:?} sr={} hop={hop_ms}ms, latency min..max ms", sr.0);
                for beta in window_betas(frontend) {
                    print!("beta {beta:<5}");
                    for (from, to) in [(440.0, 493.88), (440.0, 659.25), (440.0, 880.0), (196.0, 293.66)] {
                        let mut times = Vec::new();
                        for phase in 0..hop_ms {
                            let hold = sr.samples_in(std::time::Duration::from_millis(600 + phase));
                            let mut signal = violin_tone(from, sr, hold);
                            signal.extend(violin_tone(
                                to,
                                sr,
                                sr.samples_in(std::time::Duration::from_millis(600)),
                            ));
                            let mut source = WindowFrontend::new(sr);
                            let mut decoder = SalienceDecoder::with_beta(beta);
                            let target = Hz(to).to_midi(Hz::A4_STANDARD).0;
                            let mut latency = f32::INFINITY;
                            for (i, chunk) in signal.chunks_exact(hop).enumerate() {
                                source.process_samples(chunk);
                                let fed = (i + 1) * hop;
                                let now = fed as f64 / sr.hz() as f64;
                                let evidence = source.frame(frontend, 6144, Hz::A4_STANDARD);
                                let pitch = evidence.frame.as_ref().and_then(|f| decoder.decode(f, now));
                                if evidence.frame.is_none() {
                                    decoder.reset();
                                }
                                if fed > hold && pitch.is_some_and(|p| (p.0 - target).abs() < 0.5) {
                                    latency = (fed - hold) as f32 / sr.hz() * 1000.0;
                                    break;
                                }
                            }
                            times.push(latency);
                        }
                        print!(
                            " {from:.0}->{to:.0} {:.2}..{:.2}",
                            times.iter().copied().fold(f32::INFINITY, f32::min),
                            times.iter().copied().fold(0.0, f32::max)
                        );
                    }
                    println!();
                }
            }
        }
    }

    /// H6 accuracy edge, using the same takes/truth and β grid as the other frontends.
    /// All decoders see the very same frame; only the evidence exchange rate differs.
    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn sieve_beta_sweep() {
        for Take {
            name,
            lo,
            hi,
            must_remain,
        } in TAKES
        {
            let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
            let mut reader = hound::WavReader::open(path).unwrap();
            let sr = SampleRate(reader.spec().sample_rate);
            let samples: Vec<f32> = reader
                .samples::<i16>()
                .map(|s| s.unwrap() as f32 / 32768.0)
                .collect();
            let mut sieve = HarmonicSieve::frontend(sr, Hz::A4_STANDARD);
            let mut decoders = CANDIDATES.map(SalienceDecoder::with_beta);
            let mut verdicts: [Vec<Option<f32>>; 7] = std::array::from_fn(|_| Vec::new());
            let mut raw = Vec::new();
            let hop = (sr.hz() * BETA_CALIBRATION_DT) as usize;
            for (index, chunk) in samples.chunks_exact(hop).enumerate() {
                sieve.process_samples(chunk);
                let now = ((index + 1) * hop) as f64 / sr.hz() as f64;
                let frame = sieve.frame(Hz::A4_STANDARD);
                for (decoder, output) in decoders.iter_mut().zip(&mut verdicts) {
                    let decoded = frame.as_ref().and_then(|frame| decoder.decode(frame, now));
                    if frame.is_none() {
                        decoder.reset();
                    }
                    if now >= 1.0 {
                        output.push(decoded.map(|(midi, _)| midi));
                    }
                }
                if now >= 1.0 {
                    raw.push(frame.and_then(|f| f.argmax()).map(|(midi, _)| midi));
                }
            }
            println!("\n--- sieve {name}, truth {lo}..={hi}, {} frames ---", raw.len());
            for (label, output) in std::iter::once(("argmax".to_owned(), &raw)).chain(
                CANDIDATES
                    .iter()
                    .zip(&verdicts)
                    .map(|(beta, v)| (format!("beta {beta}"), v)),
            ) {
                let (inside, octave) = tally(output, lo..=hi);
                print!(
                    "{label:<12} in {inside:.4}% octave {octave:.4}% voiced={}/{}",
                    output.iter().flatten().count(),
                    output.len()
                );
                for MustRemain { label, midi } in must_remain {
                    print!(" {label} {:.4}%", on_note(output, *midi));
                }
                println!();
            }
        }
    }

    fn sieve_change_latency_ms(from: f32, to: f32, beta: f32, sr: SampleRate, dt: f32, phase_ms: f32) -> f32 {
        let hold = (sr.hz() * (0.6 + phase_ms / 1000.0)) as usize;
        let mut signal = violin_tone(from, sr, hold);
        signal.extend(violin_tone(to, sr, (sr.hz() * 0.6) as usize));
        let mut sieve = HarmonicSieve::frontend(sr, Hz::A4_STANDARD);
        let mut decoder = SalienceDecoder::with_beta(beta);
        let target = Hz(to).to_midi(Hz::A4_STANDARD).0;
        let hop = (sr.hz() * dt) as usize;
        for (index, chunk) in signal.chunks_exact(hop).enumerate() {
            sieve.process_samples(chunk);
            let fed = (index + 1) * hop;
            let now = fed as f64 / sr.hz() as f64;
            let frame = sieve.frame(Hz::A4_STANDARD);
            let decoded = frame.as_ref().and_then(|frame| decoder.decode(frame, now));
            if frame.is_none() {
                decoder.reset();
            }
            if fed > hold && decoded.is_some_and(|(midi, _)| (midi - target).abs() < 0.5) {
                return (fed - hold) as f32 / sr.hz() * 1000.0;
            }
        }
        f32::INFINITY
    }

    /// H6 latency edge: both device rates, four intervals, all 16 phases of the 16 ms hop.
    /// The table is a measurement, including values that miss the product's latency budget.
    #[test]
    #[ignore = "measurement sweep — run with --ignored --nocapture"]
    fn sieve_beta_latency_sweep() {
        for sr in [SampleRate(44_100), SampleRate(48_000)] {
            println!(
                "\nSieve latency sr={} hop=16ms; range across 16 step phases (ms)",
                sr.0
            );
            for beta in CANDIDATES {
                print!("beta {beta:<5}");
                for (from, to) in [(440.0, 493.88), (440.0, 659.25), (440.0, 880.0), (196.0, 293.66)] {
                    let times: Vec<f32> = (0..16)
                        .map(|phase| {
                            sieve_change_latency_ms(from, to, beta, sr, BETA_CALIBRATION_DT, phase as f32)
                        })
                        .collect();
                    print!(
                        " {from:.0}->{to:.0} {:.2}..{:.2}",
                        times.iter().copied().fold(f32::INFINITY, f32::min),
                        times.iter().copied().fold(0.0, f32::max)
                    );
                }
                println!();
            }
        }
    }

    /// The latency cadence regression used for the other frontends, on the real sieve.
    #[test]
    fn sieve_follows_a_played_octave_at_every_cadence() {
        for sr in [SampleRate(44_100), SampleRate(48_000)] {
            for dt in [0.008, 0.016, 0.020, 0.040, 0.080] {
                let ms = sieve_change_latency_ms(440.0, 880.0, SALIENCE_BETA_SIEVE, sr, dt, 0.0);
                assert!(
                    ms.is_finite() && ms <= 160.0,
                    "sieve octave sr={sr:?} dt={dt}: {ms}ms"
                );
            }
        }
    }

    /// О1 (`AsHeard`) and the production centred replay on the five real takes. Both
    /// offline lines are read at the live line's frame times.
    ///
    /// Truth is the player's bands (`TAKES`), the first second dropped as everywhere here.
    /// The centred line stays inside each player's band at least as often as the live line.
    /// Both offline lines must pass the open-G phantom-octave control and keep the octave
    /// played on purpose in `g_open_real_octave`.
    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn offline_line_on_the_takes() {
        use crate::audio::dsp::segmenter::{
            OFFLINE_CONTEXT_SECONDS,
            OFFLINE_CONTEXT_SWEEP,
        };
        use crate::audio::test_rig::Rig;
        use crate::audio::types::AnalysisSettings;
        let mut failures = Vec::new();
        for frontend in [PitchFrontend::ResonatorBank, PitchFrontend::RtSwipe] {
            for Take {
                name,
                lo,
                hi,
                must_remain,
            } in TAKES
            {
                let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
                let mut reader = hound::WavReader::open(path).unwrap();
                let sr = SampleRate(reader.spec().sample_rate);
                let samples: Vec<f32> = reader
                    .samples::<i16>()
                    .map(|s| s.unwrap() as f32 / 32768.0)
                    .collect();
                let mut rig = Rig::new(sr);
                let mut settings = AnalysisSettings::default();
                settings.resonator.frontend = frontend;
                *rig.links.settings.lock().unwrap() = settings.clone();
                rig.record_tape(TapeWindows::AsHeard);
                let mut cursor = None;
                let mut live = Vec::new();
                let mut live_t = Vec::new();
                for part in samples.chunks(Rig::chunk(sr) * 50) {
                    rig.feed(part, sr);
                    for frame in rig.melody_since(cursor) {
                        cursor = Some(frame.seq);
                        if frame.t >= 1.0 {
                            live.push(frame.pitch.map(|midi| midi.0));
                            live_t.push(frame.t);
                        }
                    }
                }
                let heard = rig.take_tape(sr);
                let pitches = decode_tape(&heard, TapeDecode::Frontend);
                let centred = Rig::reanalyse(&samples, sr, settings);
                if frontend == PitchFrontend::RtSwipe {
                    let live_notes = rig.take_timed_notes();
                    let mut report = |label: &str, notes: &[crate::audio::dsp::segmenter::TimedNote]| {
                        let verdicts: Vec<_> = live_t
                            .iter()
                            .map(|&t| {
                                let i = notes.partition_point(|note| note.offset <= t);
                                notes
                                    .get(i)
                                    .filter(|note| note.onset <= t)
                                    .map(|note| f32::from(note.note.midi.as_u8()) + note.note.cents / 100.0)
                            })
                            .collect();
                        let (inside, octave) = tally(&verdicts, lo..=hi);
                        print!(
                            "notes {name} {label}: {} in={inside:.2}% octave={octave:.2}%",
                            notes.len()
                        );
                        for MustRemain { label: pitch, midi } in must_remain {
                            let coverage = on_note(&verdicts, *midi);
                            print!(" {pitch}={coverage:.2}%");
                            if label != "live" && coverage <= 0.0 {
                                failures.push(format!("notes {label} deleted the played {pitch} in {name}"));
                            }
                        }
                        println!();
                    };
                    report("live", &live_notes);
                    for context in OFFLINE_CONTEXT_SWEEP {
                        let notes = if context == OFFLINE_CONTEXT_SECONDS {
                            centred.notes()
                        } else {
                            centred.notes_with_context(context)
                        };
                        report(&format!("{:.0} ms", context * 1000.0), &notes);
                    }
                }
                for (windows, tape, decoded) in [
                    (TapeWindows::AsHeard, &heard, &pitches),
                    (TapeWindows::Centred, &centred.tape, &centred.pitches),
                ] {
                    // Read at the live line's frame times: a centred tape's own frames sit half
                    // a window earlier.
                    let offline: Vec<Option<f32>> = live_t
                        .iter()
                        .map(|t| {
                            tape_index_at(tape, *t).and_then(|index| decoded[index].map(|(midi, _)| midi))
                        })
                        .collect();
                    // `OFFLINE_DIFF=<take>`: where the two lines disagree, as runs of rounded
                    // notes with the level the gate saw — for reading a disagreement off the
                    // take rather than off the totals.
                    if std::env::var("OFFLINE_DIFF").is_ok_and(|v| v == *name) {
                        let round = |v: Option<f32>| v.map(|m| m.round() as i32);
                        let mut k = 0;
                        while k < live.len() {
                            let key = (round(live[k]), round(offline[k]));
                            let start = k;
                            while k < live.len() && (round(live[k]), round(offline[k])) == key {
                                k += 1;
                            }
                            if key.0 != key.1 {
                                println!(
                                    "  {:.2}–{:.2}s live {:?} offline {:?} ({} frames, gated-in {})",
                                    live_t[start],
                                    live_t[k - 1],
                                    key.0,
                                    key.1,
                                    k - start,
                                    live_t[start..k]
                                        .iter()
                                        .filter(|t| {
                                            tape_index_at(tape, **t).is_some_and(|i| tape[i].frame.is_some())
                                        })
                                        .count()
                                );
                            }
                        }
                    }

                    let mut octaves = [0.0f32; 2];
                    let mut in_band = [0.0f32; 2];
                    for (k, (label, verdicts)) in
                        [("live", &live), ("offline", &offline)].into_iter().enumerate()
                    {
                        let (inside, octave) = tally(verdicts, lo..=hi);
                        in_band[k] = inside;
                        octaves[k] = octave;
                        print!(
                            "{frontend:?} {windows:?} {name} {label:<7} in={inside:.2}% octave={octave:.2}% voiced={:.2}%",
                            100.0 * verdicts.iter().flatten().count() as f32 / verdicts.len() as f32
                        );
                        for MustRemain { label, midi } in must_remain {
                            print!(" {label}={:.2}%", on_note(verdicts, *midi));
                        }
                        println!("  top: {}", top_notes(verdicts));
                    }
                    if name.starts_with("g_open_") && name.ends_with("_strokes") && octaves[1] > octaves[0] {
                        failures.push(format!(
                        "{frontend:?} {windows:?}: offline shows more phantom octave than live on {name}: \
                         {octaves:?}"
                    ));
                    }
                    for MustRemain { label, midi } in must_remain {
                        if on_note(&offline, *midi) <= 0.0 {
                            failures.push(format!(
                                "{frontend:?} {windows:?}: offline deleted the played {label} on {name}"
                            ));
                        }
                    }
                    if windows == TapeWindows::Centred && in_band[1] < in_band[0] {
                        failures.push(format!(
                            "{frontend:?} {windows:?}: in-band coverage dropped on {name}: {in_band:?}"
                        ));
                    }
                }
            }
        }
        // Every take is measured before any is judged: the table is the diagnosis.
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// H6's final product on the five takes, including the anchor, repair layer and gate.
    /// Same Rig as H0; truth is the player's bands, not a guessed frame annotation.
    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn h6_live_line() {
        use crate::audio::test_rig::Rig;
        for frontend in [
            PitchFrontend::ResonatorBank,
            PitchFrontend::RtSwipe,
            PitchFrontend::Sieve,
        ] {
            for Take {
                name,
                lo,
                hi,
                must_remain,
            } in TAKES
            {
                let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
                let mut reader = hound::WavReader::open(path).unwrap();
                let sr = SampleRate(reader.spec().sample_rate);
                let samples: Vec<f32> = reader
                    .samples::<i16>()
                    .map(|s| s.unwrap() as f32 / 32768.0)
                    .collect();
                let mut rig = Rig::new(sr);
                rig.links.settings.lock().unwrap().resonator.frontend = frontend;
                let mut cursor = None;
                let mut verdicts = Vec::new();
                for part in samples.chunks(Rig::chunk(sr) * 50) {
                    rig.feed(part, sr);
                    for frame in rig.melody_since(cursor) {
                        cursor = Some(frame.seq);
                        if frame.t >= 1.0 {
                            verdicts.push(frame.pitch.map(|midi| midi.0));
                        }
                    }
                }
                assert!(!verdicts.is_empty(), "no engine output for {name}");
                let (inside, octave) = tally(&verdicts, lo..=hi);
                print!(
                    "{frontend:?} {name} frames={} in={inside:.4}% octave={octave:.4}% voiced={}",
                    verdicts.len(),
                    verdicts.iter().flatten().count()
                );
                for MustRemain { label, midi } in must_remain {
                    print!(" {label}={:.4}%", on_note(&verdicts, *midi));
                }
                println!();
                if frontend == PitchFrontend::Sieve {
                    if name == "g_open_slow_strokes" || name == "g_open_fast_strokes" {
                        assert_eq!(octave, 0.0, "phantom octave on {name}");
                    }
                    for MustRemain { midi, .. } in must_remain {
                        assert!(
                            on_note(&verdicts, *midi) > 0.0,
                            "played note {midi} deleted on {name}"
                        );
                    }
                }
            }
        }
    }

    /// Decode one take at one β; returns the MIDI verdict per bank frame (`None` = no
    /// pitch). Drives the production `SalienceDecoder` over the production snapshot, so this
    /// measures the wired engine rather than a re-implementation of it.
    fn decode_take(name: &str, beta: f32) -> Vec<Option<f32>> {
        let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
        let mut reader = hound::WavReader::open(&path).unwrap();
        let sample_rate = SampleRate(reader.spec().sample_rate);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();

        let mut analyzer = ResonatorAnalyzer::new(sample_rate);
        let mut decoder = SalienceDecoder::with_beta(beta);
        // The bank's default publish cadence — and, by definition, the frame length the β
        // measured here is per (`BETA_CALIBRATION_DT`).
        let hop = (sample_rate.hz() * BETA_CALIBRATION_DT) as usize;
        let mut verdicts = Vec::new();
        let mut fed = 0usize;
        while fed + hop <= samples.len() {
            analyzer.process_samples(&samples[fed..fed + hop], true);
            fed += hop;
            let now = fed as f64 / sample_rate.hz() as f64;
            // Skip the first second: the bank charges from empty, so the opening frames are
            // junk for a reason that has nothing to do with this decision. (The first cut of
            // the low-register probe caught only those and "disproved" itself.)
            let snapshot = analyzer.snapshot(true, AccidentalStyle::Sharps);
            let decoded = snapshot
                .salience
                .as_ref()
                .and_then(|frame| decoder.decode(frame, now));
            if now >= 1.0 {
                verdicts.push(decoded.map(|(midi, _)| midi));
            }
        }
        verdicts
    }

    /// The per-frame argmax over the same take — the baseline the Viterbi has to beat.
    fn argmax_take(name: &str) -> Vec<Option<f32>> {
        let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
        let mut reader = hound::WavReader::open(&path).unwrap();
        let sample_rate = SampleRate(reader.spec().sample_rate);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();

        let mut analyzer = ResonatorAnalyzer::new(sample_rate);
        let hop = (sample_rate.hz() * BETA_CALIBRATION_DT) as usize;
        let mut verdicts = Vec::new();
        let mut fed = 0usize;
        while fed + hop <= samples.len() {
            analyzer.process_samples(&samples[fed..fed + hop], true);
            fed += hop;
            let snapshot = analyzer.snapshot(true, AccidentalStyle::Sharps);
            if fed as f32 / sample_rate.hz() >= 1.0 {
                verdicts.push(snapshot.fundamental().map(|(midi, _)| midi));
            }
        }
        verdicts
    }

    /// The same take through the **other frontend** — RT-SWIPE's per-frame argmax.
    ///
    /// A twin of [`argmax_take`] on purpose, down to the one-second skip: RT-SWIPE starts on a
    /// zeroed history exactly as the bank starts discharged, so the opening frames are junk
    /// for the same reason and must be dropped by the same rule, or the comparison measures
    /// warm-up instead of scoring.
    fn rtswipe_take(name: &str) -> Vec<Option<f32>> {
        let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
        let mut reader = hound::WavReader::open(&path).unwrap();
        let sample_rate = SampleRate(reader.spec().sample_rate);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();

        let mut rtswipe = RtSwipe::new(sample_rate, Hz::A4_STANDARD);
        let hop = (sample_rate.hz() * BETA_CALIBRATION_DT) as usize;
        let mut verdicts = Vec::new();
        let mut fed = 0usize;
        while fed + hop <= samples.len() {
            rtswipe.process_samples(&samples[fed..fed + hop]);
            fed += hop;
            if fed as f32 / sample_rate.hz() >= 1.0 {
                verdicts.push(
                    rtswipe
                        .frame()
                        .and_then(|frame| frame.argmax())
                        .map(|(midi, _)| midi),
                );
            }
        }
        verdicts
    }

    /// [`decode_take`]'s twin on the RT-SWIPE frontend: its frame through the production
    /// [`SalienceDecoder`] at a chosen β. This is what [`rtswipe_beta_sweep`] drives to set
    /// [`SALIENCE_BETA_RTSWIPE`], exactly as `decode_take` sets the bank's.
    fn rtswipe_decode_take(name: &str, beta: f32) -> Vec<Option<f32>> {
        let path = format!("{}/testdata/{name}.wav", env!("CARGO_MANIFEST_DIR"));
        let mut reader = hound::WavReader::open(&path).unwrap();
        let sample_rate = SampleRate(reader.spec().sample_rate);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();

        let mut rtswipe = RtSwipe::new(sample_rate, Hz::A4_STANDARD);
        let mut decoder = SalienceDecoder::with_beta(beta);
        let hop = (sample_rate.hz() * BETA_CALIBRATION_DT) as usize;
        let mut verdicts = Vec::new();
        let mut fed = 0usize;
        while fed + hop <= samples.len() {
            rtswipe.process_samples(&samples[fed..fed + hop]);
            fed += hop;
            let now = fed as f64 / sample_rate.hz() as f64;
            let decoded = rtswipe.frame().and_then(|frame| decoder.decode(&frame, now));
            if now >= 1.0 {
                verdicts.push(decoded.map(|(midi, _)| midi));
            }
        }
        verdicts
    }

    /// The sweep that sets [`SALIENCE_BETA_RTSWIPE`], the twin of [`salience_beta_sweep`].
    ///
    /// It has to be its own run, not a re-read of the bank's: the RT-SWIPE curve is a 0..1
    /// confidence where the bank's is raw salience, so the β that trades continuity against
    /// latency sits at a *different* number, and guessing it from the bank's would put the
    /// wrong exchange rate in production. Same takes, same two edges (phantom octave wants β
    /// small, note-change latency wants it large), read off the real instrument.
    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn rtswipe_beta_sweep() {
        println!("\n=== RT-SWIPE · SALIENCE_BETA sweep — % on a real note / an octave off ===");
        for Take {
            name,
            lo,
            hi,
            must_remain,
        } in TAKES
        {
            let band = lo..=hi;
            println!("\n--- {name}  (truth: MIDI {lo}..={hi}) ---");
            let report = |label: String, verdicts: &[Option<f32>]| {
                let (inside, octave) = tally(verdicts, band.clone());
                print!("  {label:<20}: in {inside:>5.1}%   octave-off {octave:>5.1}%");
                // `label` is taken by the closure's own parameter above — bind it apart rather
                // than shadow the row label mid-`print!`.
                for MustRemain {
                    label: note_label,
                    midi,
                } in must_remain
                {
                    print!("   {note_label} {:>5.1}%", on_note(verdicts, *midi));
                }
                println!();
            };
            report("argmax (no Viterbi)".to_string(), &rtswipe_take(name));
            for beta in CANDIDATES {
                report(format!("beta {beta:.1}"), &rtswipe_decode_take(name, beta));
            }
        }
        println!("\nNOTE: read against the same corrected truth as the bank sweep — see TAKES.");
    }

    /// The RT-SWIPE analogue of [`salience_beta_latency_sweep`]: note-change latency vs β on
    /// the FFT frontend, the *other* edge of the trade the sweep above only sees the octave
    /// side of. A β that never lets a note arrive scores a perfect (and useless) octave record.
    #[test]
    fn rtswipe_beta_latency_sweep() {
        println!("\n=== RT-SWIPE · SALIENCE_BETA vs note-change latency (ms) ===");
        println!("(a stuck needle reads `inf` here and 100% on a take whose note never moves)");
        let cases = [
            ("A4->B4 (2nd) ", 440.0f32, 493.88f32),
            ("A4->E5 (5th) ", 440.0, 659.25),
            ("A4->A5 (8ve) ", 440.0, 880.0),
            ("G3->D4 (low) ", 196.0, 293.66),
        ];
        print!("{:<16}", "beta");
        for (name, _, _) in cases {
            print!("{name:>16}");
        }
        println!();
        for beta in CANDIDATES {
            print!("{beta:<16.1}");
            for (_, from, to) in cases {
                let ms = rtswipe_change_latency_ms(from, to, beta);
                if ms.is_finite() {
                    print!("{ms:>16.0}");
                } else {
                    print!("{:>16}", "never");
                }
            }
            println!();
        }
    }

    /// [`change_latency_ms`] on the RT-SWIPE frontend: ms from a note change until the decoder
    /// reports the new note, at `beta`.
    fn rtswipe_change_latency_ms(from_hz: f32, to_hz: f32, beta: f32) -> f32 {
        let sample_rate = SampleRate(48_000);
        let hold = (sample_rate.hz() * 0.6) as usize;
        let mut signal = violin_tone(from_hz, sample_rate, hold);
        signal.extend(violin_tone(to_hz, sample_rate, hold));

        let target_midi = Hz(to_hz).to_midi(Hz::A4_STANDARD).0;
        let mut rtswipe = RtSwipe::new(sample_rate, Hz::A4_STANDARD);
        let mut decoder = SalienceDecoder::with_beta(beta);
        let hop = (sample_rate.hz() * BETA_CALIBRATION_DT) as usize;
        let mut fed = 0usize;
        while fed + hop <= signal.len() {
            rtswipe.process_samples(&signal[fed..fed + hop]);
            fed += hop;
            let now = fed as f64 / sample_rate.hz() as f64;
            let decoded = rtswipe.frame().and_then(|frame| decoder.decode(&frame, now));
            if fed <= hold {
                continue;
            }
            if let Some((midi, _)) = decoded
                && (midi - target_midi).abs() < 0.5
            {
                return (fed - hold) as f32 / sample_rate.hz() * 1000.0;
            }
        }
        f32::INFINITY
    }

    /// **R2's other half.** The corpus says which frontend *scores* better; this asks whether
    /// the FFT frontend keeps the one property the scorer was rebuilt for — the violin's
    /// phantom octave, on the string whose fundamental the instrument barely radiates.
    ///
    /// A corpus of resynthesized stems cannot answer this: MDB-stem-synth has no bowed open G
    /// with a crushed fundamental, and RPA at 50 cents would score an octave slip as just
    /// another miss among many. These five takes are the real instrument
    /// (`violin-recordings-are-the-ground-truth`), and `g_open_real_octave` is the control
    /// that convicts a frontend which "fixes" octaves by shoving everything down: the G4 there
    /// is *played*, and must remain.
    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn rtswipe_holds_the_octave_on_the_violin_takes() {
        println!("\n=== two frontends · same takes · same kernel · per-frame argmax ===");
        println!("(no Viterbi on either side — this is the raw evidence each frontend offers)");
        for Take {
            name,
            lo,
            hi,
            must_remain,
        } in TAKES
        {
            let band = lo..=hi;
            println!("\n--- {name}  (truth: MIDI {lo}..={hi}) ---");
            let report = |label: &str, verdicts: &[Option<f32>]| {
                let (inside, octave) = tally(verdicts, band.clone());
                print!("  {label:<18}: in {inside:>5.1}%   octave-off {octave:>5.1}%");
                // `label` is taken by the closure's own parameter above — bind it apart rather
                // than shadow the row label mid-`print!`.
                for MustRemain {
                    label: note_label,
                    midi,
                } in must_remain
                {
                    print!("   {note_label} {:>5.1}%", on_note(verdicts, *midi));
                }
                println!();
            };
            let bank = argmax_take(name);
            let fft = rtswipe_take(name);
            report("bank argmax", &bank);
            println!("      says: {}", top_notes(&bank));
            report("RT-SWIPE argmax", &fft);
            println!("      says: {}", top_notes(&fft));
        }
        println!(
            "\nNOTE: on `g_open_real_octave` the player bowed G3 AND the octave (G#4, a \
             semitone\n  sharp — the take, not an error), so both are inside the band: read \
             its two\n  right-hand columns, not its `in` figure. G4 there is unresolvable — \
             the phantom\n  octave of G3 and a flat reading of the bowed G#4 are the same \
             bin. On the strokes\n  the band is 55..=55, so `octave-off` there IS the phantom."
        );
    }

    /// Percentage of frames landing inside `band` (inclusive, MIDI), and the percentage that
    /// are an octave of something in it.
    fn tally(verdicts: &[Option<f32>], band: std::ops::RangeInclusive<i32>) -> (f32, f32) {
        let total = verdicts.len().max(1) as f32;
        let mut inside = 0u32;
        let mut octave = 0u32;
        for midi in verdicts.iter().flatten() {
            let rounded = midi.round() as i32;
            if band.contains(&rounded) {
                inside += 1;
            } else if band.contains(&(rounded - 12)) || band.contains(&(rounded + 12)) {
                octave += 1;
            }
        }
        (100.0 * inside as f32 / total, 100.0 * octave as f32 / total)
    }

    /// The takes, and the truth of each — **as the player stated it**, never as guessed. The
    /// trills are fingers in first position, so every note from the open string to +7 is real
    /// content (`testdata/README.md`).
    ///
    /// The last column is what makes `g_open_real_octave` a **control** rather than another
    /// take: notes that must **remain**. An in-band tally cannot convict anything there,
    /// because G3 is itself in the band — a decoder frozen on G3 for the whole take scores
    /// "100% in band" while having missed the entire point. Only "how many frames are on the
    /// octave the player actually bowed" can tell tracking from paralysis, and the sweep's
    /// low-β rows are exactly that failure caught in the act.
    ///
    /// ⚠ **Corrected 2026-07-16 — the octave take's truth was G♯4, not G4.** This table said
    /// `55..=67` / `G4`, and `testdata/README.md` says otherwise in as many words: *"the
    /// played octave came out about a semitone sharp (reported as G♯4, ~415 Hz rather than
    /// 392). That is the take, not a detector error — confirmed by the player"*. So the band
    /// **excluded the note the player actually bowed**, `tally` filed it under *octave-off*,
    /// and the `must_remain` column watched a note nobody played. Both frontends read G♯4 as
    /// the take's second-most-common note (bank 30 %, RT-SWIPE 35 %), which is the take
    /// agreeing with its README rather than with this table.
    ///
    /// This is the very mistake the README exists to prevent — *"a take whose truth is
    /// guessed will be used to prove whatever the guess was"* — and it had been guessed here.
    /// ⚠ It moves `salience_beta_sweep`'s numbers for this take (they were read against the
    /// wrong truth); the ranking of β is unlikely to change, but the figures are not the ones
    /// previously written down.
    ///
    /// G4 (67) stays genuinely ambiguous on this take and no tally can resolve it: it is both
    /// the phantom octave of the open G *and* a semitone-flat reading of the bowed G♯4.
    const TAKES: [Take; 5] = [
        Take {
            name:        "g_open_slow_strokes",
            lo:          55,
            hi:          55,
            must_remain: &[],
        },
        Take {
            name:        "g_open_fast_strokes",
            lo:          55,
            hi:          55,
            must_remain: &[],
        },
        Take {
            name:        "g_open_real_octave",
            lo:          55,
            hi:          68,
            must_remain: &[
                MustRemain {
                    label: "G3",
                    midi:  55,
                },
                MustRemain {
                    label: "G#4",
                    midi:  68,
                },
            ],
        },
        Take {
            name:        "g_string_trill",
            lo:          55,
            hi:          62,
            must_remain: &[],
        },
        Take {
            name:        "a_string_trill",
            lo:          69,
            hi:          76,
            must_remain: &[],
        },
    ];

    /// One row of [`TAKES`]. Named fields rather than a tuple because three sweeps destructure
    /// it and `lo`/`hi` are two `i32` that mean opposite ends of the same band — the one pair
    /// a positional reading can silently swap.
    struct Take {
        /// File stem under `testdata/`, without the extension.
        name:        &'static str,
        /// Inclusive MIDI band of the take's truth, as the player stated it.
        lo:          i32,
        hi:          i32,
        /// See the table's docs: notes that must keep being found, so paralysis inside the
        /// band cannot pass for tracking. Empty where the band alone convicts.
        must_remain: &'static [MustRemain],
    }

    /// A note the take really contains, under the name the player used for it.
    struct MustRemain {
        label: &'static str,
        midi:  i32,
    }

    /// What a frontend actually says, most common first — the take's content by name rather
    /// than filed into buckets someone chose in advance.
    ///
    /// This exists because of the mistake `testdata/README.md` records: `g_string_trill` was
    /// once written up as the detector "spreading a fourth above the open G", when the player
    /// had simply been playing first position and the probe's G3/G4 buckets were filing real
    /// notes under "other". A histogram cannot make that error — it names what is there and
    /// lets the reader compare it to what the player says they played.
    fn top_notes(verdicts: &[Option<f32>]) -> String {
        let total = verdicts.len().max(1) as f32;
        let mut histogram: std::collections::BTreeMap<i32, u32> = Default::default();
        for midi in verdicts.iter().flatten() {
            *histogram.entry(midi.round() as i32).or_default() += 1;
        }
        let mut ranked: Vec<(i32, u32)> = histogram.into_iter().collect();
        ranked.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let names = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
        ranked
            .iter()
            .take(6)
            .map(|(midi, count)| {
                format!(
                    "{}{} {:.0}%",
                    names[(midi.rem_euclid(12)) as usize],
                    midi / 12 - 1,
                    100.0 * *count as f32 / total
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Percentage of frames sitting on exactly `midi`.
    fn on_note(verdicts: &[Option<f32>], midi: i32) -> f32 {
        let total = verdicts.len().max(1) as f32;
        let hits = verdicts
            .iter()
            .flatten()
            .filter(|m| m.round() as i32 == midi)
            .count();
        100.0 * hits as f32 / total
    }

    /// A bowed-string-ish tone: fundamental + partials, since a pure sine has no octave
    /// ambiguity at all and would flatter any scorer.
    fn violin_tone(frequency_hz: f32, sample_rate: SampleRate, len: usize) -> Vec<f32> {
        let partials = [1.0f32, 0.8, 0.6, 0.35, 0.2];
        (0..len)
            .map(|i| {
                let t = i as f32 / sample_rate.hz();
                partials
                    .iter()
                    .enumerate()
                    .map(|(h, a)| a * (std::f32::consts::TAU * frequency_hz * (h + 1) as f32 * t).sin())
                    .sum::<f32>()
                    / 3.0
            })
            .collect()
    }

    /// Milliseconds from a note change until the decoder reports the new note, at `beta`.
    ///
    /// **The other edge of the trade, and the one that convicts a stuck needle.** A decoder
    /// that never moves scores beautifully on a take whose note never changes — which is
    /// three of the five takes above. Only this can tell "it is right" from "it is stuck".
    ///
    /// `frame_dt` is the bank's publish cadence to decode at — `BETA_CALIBRATION_DT` for the
    /// sweep; others for [`note_change_latency_is_a_time_not_a_frame_count`].
    fn change_latency_ms(from_hz: f32, to_hz: f32, beta: f32, frame_dt: f32) -> f32 {
        let sample_rate = SampleRate(48_000);
        let hold = (sample_rate.hz() * 0.6) as usize;
        let mut signal = violin_tone(from_hz, sample_rate, hold);
        signal.extend(violin_tone(to_hz, sample_rate, hold));

        let target_midi = Hz(to_hz).to_midi(Hz::A4_STANDARD).0;
        let mut analyzer = ResonatorAnalyzer::new(sample_rate);
        let mut decoder = SalienceDecoder::with_beta(beta);
        let hop = (sample_rate.hz() * frame_dt) as usize;
        let mut fed = 0usize;
        while fed + hop <= signal.len() {
            analyzer.process_samples(&signal[fed..fed + hop], true);
            fed += hop;
            let now = fed as f64 / sample_rate.hz() as f64;
            let snapshot = analyzer.snapshot(true, AccidentalStyle::Sharps);
            let decoded = snapshot
                .salience
                .as_ref()
                .and_then(|frame| decoder.decode(frame, now));
            if fed <= hold {
                continue;
            }
            if let Some((midi, _)) = decoded
                && (midi - target_midi).abs() < 0.5
            {
                return (fed - hold) as f32 / sample_rate.hz() * 1000.0;
            }
        }
        f32::INFINITY
    }

    #[test]
    #[ignore = "needs no testdata — run with --ignored --nocapture"]
    fn salience_beta_latency_sweep() {
        println!("\n=== SALIENCE_BETA vs note-change latency (ms) ===");
        println!("(a stuck needle reads `inf` here and 100% on a take whose note never moves)");
        let cases = [
            ("A4->B4 (2nd) ", 440.0f32, 493.88f32),
            ("A4->E5 (5th) ", 440.0, 659.25),
            ("A4->A5 (8ve) ", 440.0, 880.0),
            ("G3->D4 (low) ", 196.0, 293.66),
        ];
        print!("{:<16}", "beta");
        for (name, _, _) in cases {
            print!("{name:>16}");
        }
        println!();
        for beta in CANDIDATES {
            print!("{beta:<16.1}");
            for (_, from, to) in cases {
                let ms = change_latency_ms(from, to, beta, BETA_CALIBRATION_DT);
                if ms.is_finite() {
                    print!("{ms:>16.0}");
                } else {
                    print!("{:>16}", "never");
                }
            }
            println!();
        }
    }

    /// REGRESSION: a **played** octave is followed at every bank cadence the slider offers
    /// (`ResonatorSettings::update_ms`, 8..80 ms) — the real-bank twin of
    /// `tests::a_takeover_is_timed_in_seconds_not_in_frames`.
    ///
    /// With β charged per frame (see [`BETA_CALIBRATION_DT`]), a coarse cadence heard a
    /// fraction of the evidence per second against the same leap cost. Measured 2026-09-23,
    /// A4→A5, ms at 8/10/16/20/30/40/60/80 ms frames: 72 90 88 340 **never never never
    /// never** — from 30 ms up, the octave the user played was simply not believed. The same
    /// table with β per second: 88 230 88 140 270 80 180 280.
    ///
    /// Those numbers are not flat, and this does not pretend they are: A5's even partials are
    /// A4's whole series, so the two are a near-tie on the bank's salience, and a tie's
    /// takeover time is sensitive to where the frames happen to fall. So the bound is "is
    /// followed, within half a second", which is what was broken — not the octave latency
    /// budget, which `segmenter::end_to_end_latency_probe` holds at the default cadence.
    #[test]
    fn a_played_octave_is_followed_at_every_cadence() {
        for frame_dt in [0.008f32, 0.016, 0.030, 0.040, 0.060, 0.080] {
            let ms = change_latency_ms(440.0, 880.0, SALIENCE_BETA_BANK, frame_dt);
            assert!(
                ms <= 500.0,
                "A4->A5 at {:.0} ms bank frames: followed after {ms} ms — the cadence slider is \
                 deciding whether a played octave is heard",
                frame_dt * 1000.0
            );
        }
    }

    #[test]
    #[ignore = "needs testdata/*.wav — run with --ignored --nocapture"]
    fn salience_beta_sweep() {
        println!("\n=== SALIENCE_BETA sweep — % of frames on a real note / an octave off ===");
        for Take {
            name,
            lo,
            hi,
            must_remain,
        } in TAKES
        {
            let band = lo..=hi;
            println!("\n--- {name}  (truth: MIDI {lo}..={hi}) ---");
            let report = |label: String, verdicts: &[Option<f32>]| {
                let (inside, octave) = tally(verdicts, band.clone());
                print!("  {label:<20}: in {inside:>5.1}%   octave-off {octave:>5.1}%");
                // `label` is taken by the closure's own parameter above — bind it apart rather
                // than shadow the row label mid-`print!`.
                for MustRemain {
                    label: note_label,
                    midi,
                } in must_remain
                {
                    print!("   {note_label} {:>5.1}%", on_note(verdicts, *midi));
                }
                println!();
            };
            report("argmax (no Viterbi)".to_string(), &argmax_take(name));
            for beta in CANDIDATES {
                report(format!("beta {beta:.1}"), &decode_take(name, beta));
            }
        }
        println!(
            "\nNOTE: `g_open_real_octave` counts the played octave (G#4) as INSIDE (band \
             55..=68) — a\n  decoder that 'fixes' octaves by shoving everything down reads \
             100% there AND on the\n  strokes. The strokes' band is 55..=55, so the contrast \
             is what convicts."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::dsp::analysis_math::SPIRAL_BINS_PER_SEMITONE;
    use crate::audio::dsp::swipe::SwipeKernel;
    use crate::core_types::pitch::{
        Hz,
        Midi,
    };

    /// REGRESSION, and it was total: **the bank's span is a slider, and the decoder assumed
    /// it was the default.**
    ///
    /// `ResonatorSettings::max_midi` is user-facing — the bank is a per-sample IIR, so its
    /// span is a direct CPU dial "kept user-adjustable for weak devices". The salience curve
    /// is therefore only as long as *that* bank. The trellis meanwhile built its grid from
    /// `TRACKED_MIN_MIDI..TRACKED_MAX_MIDI` unconditionally and read the curve at
    /// `offset + state`.
    ///
    /// At the C8 default the last state lands on the curve's last bin — it fitted by
    /// **exactly nothing**, so every test and every default run passed and the bug was
    /// invisible. On the ceiling this test uses (C6, which is what was actually in the
    /// user's persisted settings) it read 192 bins past the end and panicked **on the audio
    /// thread**. That kills the bank worker, so the staff and the pitch roll just go empty:
    /// no error, no log, nothing to see. The report was "вообще нот нет".
    ///
    /// The lesson is the one this project keeps relearning from the other side: a user knob
    /// reached the detector. Here it did not bend the decision — it deleted it.
    #[test]
    fn a_bank_narrower_than_the_pitch_domain_decodes_instead_of_panicking() {
        let bps = SPIRAL_BINS_PER_SEMITONE as f32;
        // C0..C6 — verbatim from ~/.local/share/fretboard/app.ron when this was reported.
        let (min_midi, max_midi) = (12.0f32, 84.0f32);
        let kernel = SwipeKernel::new(bps);

        // A4 with partials, so there is a genuine harmonic series inside the narrow bank.
        let len = ((max_midi - min_midi) * bps) as usize + 1;
        let mut column = vec![0.0f32; len];
        for (index, amplitude) in [1.0f32, 0.8, 0.6, 0.35].into_iter().enumerate() {
            let hz = 440.0 * (index + 1) as f32;
            let midi = Hz(hz).to_midi(Hz::A4_STANDARD).0;
            let bin = ((midi - min_midi) * bps).round() as usize;
            if bin < len {
                column[bin] += amplitude;
            }
        }

        let frame = SalienceFrame::score(&column, Midi(min_midi), bps, &kernel).unwrap();
        let mut decoder = SalienceDecoder::default();
        let decoded = decoder.decode(&frame, 0.0);

        let (midi, _) = decoded.expect("a narrow bank must still decode the note inside it");
        assert!(
            (midi - 69.0).abs() < 0.5,
            "decoded {midi} on a C0..C6 bank; A4 is inside it and should be found"
        );
    }

    /// REGRESSION: how long sustained evidence takes to move the path is a **time**, and the
    /// bank's publish cadence — `ResonatorSettings::update_ms`, a user slider over 8..80 ms —
    /// must not decide it.
    ///
    /// β used to be charged per frame while the trellis's transitions were already rates per
    /// second, so a takeover cost a fixed number of *frames*: measured here, 24 ms at 8 ms
    /// frames and 240 ms at 80 — ×10 across the slider, three frames every time. Live, the
    /// fine end let the bank's release junk overturn a held note fast enough to be written
    /// as a ghost (`core::tests::release_ghosts_…`), and the coarse end never followed a
    /// played octave at all (the bank twin in `beta_sweep`). See [`BETA_CALIBRATION_DT`].
    ///
    /// Synthetic on purpose: two fixed humps and nothing else, so the only thing that differs
    /// between the runs is the frame length. The tolerance is one frame of the coarser
    /// cadence — a takeover is only observable on a frame boundary, and at 80 ms nothing can
    /// report one sooner than 80 ms after it.
    #[test]
    fn a_takeover_is_timed_in_seconds_not_in_frames() {
        let bps = SPIRAL_BINS_PER_SEMITONE as f32;
        let min_midi = 12.0f32;
        let len = ((108.0 - min_midi) * bps) as usize + 1;
        // A4 and A5 as two small triangular humps: `a` and `b` are their saliences.
        let frame = |a: f32, b: f32| {
            let mut curve = vec![0.0f32; len];
            for (midi, peak) in [(69.0f32, a), (81.0, b)] {
                let centre = ((midi - min_midi) * bps) as usize;
                for offset in 0..=4usize {
                    let s = peak * (1.0 - offset as f32 / 5.0);
                    curve[centre - offset] = s;
                    curve[centre + offset] = s;
                }
            }
            SalienceFrame::from_curve(curve.clone(), curve, Midi(min_midi), bps)
        };
        // Held A4, then A5 leads by 0.1 — a clear lead, so the takeover is quick and the
        // frame-count law shows at full size rather than behind a ceiling.
        let takeover_ms = |dt: f64| {
            let mut decoder = SalienceDecoder::default();
            let mut t = 0.0f64;
            while t < 0.3 {
                t += dt;
                decoder.decode(&frame(1.0, 0.9), t);
            }
            let change = t;
            while t < change + 2.0 {
                t += dt;
                let (midi, _) = decoder.decode(&frame(0.9, 1.0), t).unwrap();
                if (midi - 81.0).abs() < 0.5 {
                    return ((t - change) * 1000.0) as f32;
                }
            }
            panic!("A5 never took over at {:.0} ms frames", dt * 1000.0);
        };

        let reference = takeover_ms(BETA_CALIBRATION_DT as f64);
        for dt in [0.008f32, 0.040, 0.080] {
            let ms = takeover_ms(dt as f64);
            let slack = dt.max(BETA_CALIBRATION_DT) * 1000.0;
            assert!(
                (ms - reference).abs() <= slack,
                "A5 took over after {ms:.0} ms at {:.0} ms frames but {reference:.0} ms at {:.0} — \
                 the cadence slider is deciding how fast the decoder believes evidence",
                dt * 1000.0,
                BETA_CALIBRATION_DT * 1000.0
            );
        }
    }

    /// The bank's fine pitch (and therefore its cents) survives a snap untouched —
    /// the snap only ever moves whole octaves.
    #[test]
    fn snap_preserves_fine_pitch() {
        let mut m = MelodyTracker::default();
        // Bank hears A4 17 cents sharp but an octave up; anchor says A4.
        let (midi, _) = m.pin_and_gate(Some((81.17, 0.9)), Some((69.0, 0.9))).unwrap();
        assert!((midi - 69.17).abs() < 1e-4, "snapped to {midi}, expected 69.17");
    }

    /// The bank's octave wandering — the failure Phase 1.3 saw live — is corrected
    /// when pYIN is confident and agrees on the pitch class.
    #[test]
    fn snap_fixes_bank_octave_wandering() {
        // Bank crowned the 2nd harmonic: A5 instead of A4.
        let mut m = MelodyTracker::default();
        let (midi, _) = m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.9))).unwrap();
        assert!(
            (midi - 69.0).abs() < 1e-4,
            "expected the anchor's octave, got {midi}"
        );
        // Bank fell to the sub-octave: A3 instead of A4.
        let mut m = MelodyTracker::default();
        let (midi, _) = m.pin_and_gate(Some((57.0, 0.9)), Some((69.0, 0.9))).unwrap();
        assert!(
            (midi - 69.0).abs() < 1e-4,
            "expected the anchor's octave, got {midi}"
        );
    }

    /// REGRESSION: intermittent wandering must be corrected *indefinitely*.
    ///
    /// The bank flip-flops f0/2·f0 as the 2nd harmonic drifts. Every frame the bank
    /// gets right resets the dispute, so the run never reaches
    /// `LEAP_CONFIRM_FRAMES` and the snap keeps fixing it — for as long as the note
    /// lasts, not just for the first few frames.
    #[test]
    fn intermittent_wandering_is_corrected_indefinitely() {
        let mut m = MelodyTracker::default();
        for i in 0..40 {
            // Alternate: correct A4, then a crowned-overtone A5.
            let bank = if i % 2 == 0 { 69.0 } else { 81.0 };
            let (midi, _) = m.pin_and_gate(Some((bank, 0.9)), Some((69.0, 0.9))).unwrap();
            assert!(
                (midi - 69.0).abs() < 1e-4,
                "frame {i}: wandering should stay corrected, got {midi}"
            );
        }
    }

    /// REGRESSION: a STALE anchor must not drag a fresh note an octave off.
    ///
    /// For ~128 ms after a leap the anchor is still on the previous note. Without the
    /// pitch-class guard, a fresh E5 (76) snapped toward a stale A4 (69) lands on
    /// E4 (64) — the naive snap's octave blunder. The bank is ~100 ms fresher, so it
    /// must win outright and immediately: the pitch classes differ, so no waiting.
    #[test]
    fn stale_anchor_does_not_drag_a_fresh_leap() {
        let mut m = MelodyTracker::default();
        let (midi, _) = m.pin_and_gate(Some((76.0, 0.9)), Some((69.0, 0.9))).unwrap();
        assert!(
            (midi - 76.0).abs() < 1e-4,
            "a stale anchor a fifth away must not move the note; got {midi}"
        );
    }

    /// REGRESSION: a sustained octave LEAP must be believed once the dispute is
    /// unbroken past `LEAP_CONFIRM_FRAMES`.
    ///
    /// This is the case the pitch-class guard provably cannot catch — A4 and A5 are
    /// the same pitch class — and it is what made an octave leap take 261 ms end to
    /// end when the anchor was trusted outright.
    #[test]
    fn sustained_octave_leap_is_believed() {
        let mut m = MelodyTracker::default();
        // Settled on A4: bank and anchor agree.
        for _ in 0..4 {
            m.pin_and_gate(Some((69.0, 0.9)), Some((69.0, 0.9)));
        }
        // Player leaps to A5. The anchor stays on A4 for ~128 ms.
        let mut midi = 0.0;
        for _ in 0..=LEAP_CONFIRM_FRAMES {
            midi = m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.9))).unwrap().0;
        }
        assert!(
            (midi - 81.0).abs() < 1e-4,
            "an unbroken octave dispute is a real leap; got {midi}"
        );
    }

    /// …and the leap is held once believed, rather than flapping back on the next
    /// frame while the anchor is still catching up.
    #[test]
    fn believed_leap_stays_believed() {
        let mut m = MelodyTracker::default();
        for _ in 0..=LEAP_CONFIRM_FRAMES {
            m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.9)));
        }
        for i in 0..8 {
            let (midi, _) = m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.9))).unwrap();
            assert!(
                (midi - 81.0).abs() < 1e-4,
                "frame {i}: leap flapped back to {midi}"
            );
        }
    }

    /// Once the anchor catches up to the leap, the snap is back on duty: the bank's
    /// octave is pinned again, so wandering *after* a leap is still corrected.
    #[test]
    fn snap_resumes_after_the_anchor_catches_up() {
        let mut m = MelodyTracker::default();
        for _ in 0..=LEAP_CONFIRM_FRAMES {
            m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.9))); // leap, anchor stale
        }
        m.pin_and_gate(Some((81.0, 0.9)), Some((81.0, 0.9))); // anchor arrives → agreement
        // Now the bank wanders down an octave; the anchor must fix it at once.
        let (midi, _) = m.pin_and_gate(Some((69.0, 0.9)), Some((81.0, 0.9))).unwrap();
        assert!(
            (midi - 81.0).abs() < 1e-4,
            "snap should be live again, got {midi}"
        );
    }

    /// Silence resets the dispute, so the next phrase is judged on its own.
    #[test]
    fn silence_resets_the_dispute() {
        let mut m = MelodyTracker::default();
        for _ in 0..=LEAP_CONFIRM_FRAMES {
            m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.9))); // build an unbroken dispute
        }
        m.pin_and_gate(None, Some((69.0, 0.9)));
        // A fresh phrase whose bank octave is wrong must be corrected immediately,
        // not inherit the previous phrase's dispute and be believed.
        let (midi, _) = m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.9))).unwrap();
        assert!(
            (midi - 69.0).abs() < 1e-4,
            "dispute leaked across silence, got {midi}"
        );
    }

    /// REGRESSION: with **no** anchor to snap against, a lone slip must still be
    /// rejected outright rather than passed on as a wrong note.
    ///
    /// This is layer 3's whole reason to exist: layer 2 stands down exactly when pYIN
    /// has no opinion, and that is when a bank slip would otherwise reach the panels.
    /// It must come back as `None` — the same as silence — because downstream a gap is
    /// absorbed by the staff's release grace while a wrong-octave frame tears the held
    /// note in two and restarts its timer.
    #[test]
    fn lone_slip_is_a_gap_not_a_wrong_note() {
        let mut m = MelodyTracker::default();
        for _ in 0..5 {
            assert!(m.pin_and_gate(Some((69.0, 0.9)), None).is_some()); // establish A4
        }
        assert!(
            m.pin_and_gate(Some((81.0, 0.9)), None).is_none(),
            "a lone slip must be dropped, not passed on"
        );
        assert!(
            m.pin_and_gate(Some((71.0, 0.9)), None).is_some(),
            "a trill-sized interval must still pass"
        );
    }

    /// An unconfident anchor has no opinion: the bank keeps its own octave rather
    /// than being snapped to a guess made on an unvoiced frame.
    #[test]
    fn unconfident_anchor_is_ignored() {
        let mut m = MelodyTracker::default();
        let (midi, _) = m.pin_and_gate(Some((81.0, 0.9)), Some((69.0, 0.1))).unwrap();
        assert!(
            (midi - 81.0).abs() < 1e-4,
            "expected the bank's octave, got {midi}"
        );
    }

    /// No bank → no melody note. The bank *is* the melody line; pYIN alone is the
    /// slow path this module exists to get off of.
    #[test]
    fn no_bank_no_note() {
        let mut m = MelodyTracker::default();
        assert!(m.pin_and_gate(None, Some((69.0, 0.9))).is_none());
    }

    /// With no anchor at all (no reading yet) the bank passes through.
    #[test]
    fn bank_passes_through_without_an_anchor() {
        let mut m = MelodyTracker::default();
        let (midi, strength) = m.pin_and_gate(Some((69.5, 0.7)), None).unwrap();
        assert!((midi - 69.5).abs() < 1e-4);
        assert!((strength - 0.7).abs() < 1e-4);
    }
}
