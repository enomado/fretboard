//! Note scores for the live segmenter and the centred tape, against native MDB f0.

use super::{
    Annotation,
    CONCERT_PITCH_HZ,
    RPA_TOLERANCE_CENTS,
    bench_selected_tracks,
    corpus_audio,
    jobs_from_env,
    selected_tracks,
};
use crate::audio::dsp::segmenter::{
    OFFLINE_CONTEXT_SWEEP,
    TimedNote,
};
use crate::audio::test_rig::Rig;
use crate::audio::types::{
    AnalysisSettings,
    PitchFrontend,
    StaffNote,
};
use crate::core_types::pitch::Midi;

const ONSET_TOLERANCE: f64 = 0.05;
const MIN_OFFSET_TOLERANCE: f64 = 0.05;
const OFFSET_RATIO: f64 = 0.2;

/// Build the reference at the native annotation hop. Every contiguous voiced run
/// within the same semitone's ±50-cent cell is one note. Keep even short runs
/// through a semitone boundary and use the first timestamp after the run as its end.
fn reference_notes(annotation: &Annotation, end: f64) -> Vec<TimedNote> {
    let len = annotation.times.partition_point(|&t| f64::from(t) < end);
    let labels: Vec<_> = annotation.midi[..len]
        .iter()
        .map(|pitch| pitch.map(|m| Midi(m).nearest_note().0))
        .collect();
    let mut first = 0;
    let mut notes = Vec::new();
    for run in labels.chunk_by(|a, b| a == b) {
        let next = first + run.len();
        if let Some(midi) = run[0] {
            notes.push(TimedNote {
                note:   StaffNote { midi, cents: 0.0 },
                onset:  f64::from(annotation.times[first]),
                offset: annotation.times.get(next).map_or(end, |&t| f64::from(t).min(end)),
            });
        }
        first = next;
    }
    notes
}

/// Find an augmenting path so an early ambiguous match cannot consume the only
/// reference available to a later estimate.
fn augment(
    estimate: usize,
    edges: &[Vec<usize>],
    owners: &mut [Option<usize>],
    visited: &mut [bool],
) -> bool {
    for &reference in &edges[estimate] {
        if std::mem::replace(&mut visited[reference], true) {
            continue;
        }
        if owners[reference].is_none_or(|other| augment(other, edges, owners, visited)) {
            owners[reference] = Some(estimate);
            return true;
        }
    }
    false
}

fn count_matches(reference: &[TimedNote], estimates: &[TimedNote], with_offset: bool) -> usize {
    let pitch = |n: &TimedNote| f32::from(n.note.midi.as_u8()) * 100.0 + n.note.cents;
    let edges: Vec<Vec<_>> = estimates
        .iter()
        .map(|est| {
            let first = reference.partition_point(|r| r.onset < est.onset - ONSET_TOLERANCE);
            reference[first..]
                .iter()
                .take_while(|r| r.onset <= est.onset + ONSET_TOLERANCE)
                .enumerate()
                .filter(|(_, r)| {
                    (pitch(r) - pitch(est)).abs() <= RPA_TOLERANCE_CENTS
                        && (!with_offset
                            || (est.offset - r.offset).abs()
                                <= MIN_OFFSET_TOLERANCE.max(OFFSET_RATIO * (r.offset - r.onset)))
                })
                .map(|(i, _)| first + i)
                .collect()
        })
        .collect();
    let mut owners = vec![None; reference.len()];
    let mut visited = vec![false; reference.len()];
    (0..estimates.len())
        .filter(|&estimate| {
            visited.fill(false);
            augment(estimate, &edges, &mut owners, &mut visited)
        })
        .count()
}

#[derive(Clone, Copy, Default)]
struct NoteScore {
    estimated: usize,
    reference: usize,
    onset:     usize,
    offset:    usize,
}

impl NoteScore {
    fn score(reference: &[TimedNote], estimated: &[TimedNote]) -> Self {
        Self {
            estimated: estimated.len(),
            reference: reference.len(),
            onset:     count_matches(reference, estimated, false),
            offset:    count_matches(reference, estimated, true),
        }
    }

    fn merge(&mut self, other: Self) {
        self.estimated += other.estimated;
        self.reference += other.reference;
        self.onset += other.onset;
        self.offset += other.offset;
    }

    fn f1(self, matches: usize) -> f64 {
        200.0 * matches as f64 / (self.estimated + self.reference).max(1) as f64
    }

    fn report(self, label: &str) {
        println!(
            "{label:<17} {:>6}/{:<6} notes  onset {:>6.2}% ({:>5})  onset+offset {:>6.2}% ({:>5})",
            self.estimated,
            self.reference,
            self.f1(self.onset),
            self.onset,
            self.f1(self.offset),
            self.offset
        );
    }
}

#[test]
#[ignore = "needs datasets/MDB-stem-synth; run in release"]
fn notes_on_corpus() {
    let frontend = match std::env::var("PITCH_BENCH_FRONTEND").as_deref() {
        Ok("spectral_yin") => PitchFrontend::SpectralYin,
        Ok("rtswipe") | Err(_) => PitchFrontend::RtSwipe,
        Ok(other) => panic!("unsupported note-benchmark frontend {other:?}"),
    };
    let mut settings = AnalysisSettings::default();
    settings.resonator.frontend = frontend;
    assert_eq!(settings.concert_pitch_hz, CONCERT_PITCH_HZ);

    let selected = selected_tracks();
    let jobs = jobs_from_env();
    println!(
        "=== О3 {frontend:?}, {} tracks, {jobs} threads ===",
        selected.len()
    );
    let finished = bench_selected_tracks(&selected, jobs, |audio, annotation| {
        let (rate, samples) = corpus_audio(audio);
        let reference = reference_notes(annotation, samples.len() as f64 / f64::from(rate.0));
        let centred = Rig::reanalyse(&samples, rate, settings.clone());
        let live = NoteScore::score(&reference, &centred.live_notes);
        let offline = OFFLINE_CONTEXT_SWEEP
            .map(|context| NoteScore::score(&reference, &centred.notes_with_context(context)));
        (live, offline)
    });
    let mut live_total = NoteScore::default();
    let mut offline_totals = [NoteScore::default(); OFFLINE_CONTEXT_SWEEP.len()];
    for (index, (live, offline)) in finished {
        println!("{}", selected[index].0);
        live.report("live");
        live_total.merge(live);
        for ((context, total), score) in OFFLINE_CONTEXT_SWEEP
            .into_iter()
            .zip(&mut offline_totals)
            .zip(offline)
        {
            score.report(&format!("offline {:>3.0} ms", context * 1000.0));
            total.merge(score);
        }
    }
    println!("=== totals ===");
    live_total.report("live");
    for (context, total) in OFFLINE_CONTEXT_SWEEP.into_iter().zip(offline_totals) {
        total.report(&format!("offline {:>3.0} ms", context * 1000.0));
    }
}

#[test]
fn note_matching_counts_each_note_once_and_checks_offset() {
    let note = |onset, offset| {
        TimedNote {
            note: StaffNote {
                midi:  Midi(60.0).nearest_note().0,
                cents: 0.0,
            },
            onset,
            offset,
        }
    };
    let reference = [note(0.10, 0.15), note(0.18, 0.22)];
    let estimates = [note(0.14, 0.22), note(0.20, 0.24), note(0.21, 0.25)];
    assert_eq!(count_matches(&reference, &estimates, false), 2);
    assert_eq!(count_matches(&reference, &estimates, true), 1);
    // Matching the first estimate to the first reference would lose a match.
    let ambiguous = [note(0.14, 0.16), note(0.07, 0.15)];
    assert_eq!(count_matches(&reference, &ambiguous, false), 2);
}
