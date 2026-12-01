// Platform-agnostic analysis, shared by both engines (see `core`/`dsp`).
mod core;
// Private, in every build: the panels read finished values off `TunerReading` and
// have no business reaching into the DSP.
//
// It used to be `pub(crate)` under `cfg(test)` so the end-to-end latency probe could
// live in `app::staff_panel` and drive the real bank + tracker from there. It no
// longer has to reach across: note segmentation moved into `dsp::segmenter`, so the
// whole path the probe measures — bank → melody → segmenter — is now inside `dsp`,
// and the probe sits next to it. The test that must never be missing is still there
// (its absence is how the melody line came to be driven from pYIN alone at 128 ms
// without anyone noticing); it simply no longer needs a hole in the wall.
mod dsp;
// Схема id входов и навигация по списку входов: общая для движка и UI.
pub mod input_route;
pub(crate) mod sample_rate;
// The engine wired as the platform layers wire it, for tests that must measure what ships
// (`core`'s wiring tests, `dsp::pitch_bench`'s melody line).
#[cfg(all(not(test), not(target_arch = "wasm32")))]
mod test_rig;
#[cfg(test)]
pub(crate) mod test_rig;
#[cfg(not(target_arch = "wasm32"))]
pub mod wav_diagnostic;
// The engine's public vocabulary: settings, readings, statuses. Imported from here by
// path (`crate::audio::types::X`), not re-exported, so the origin stays visible.
pub mod types;

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod wasm;
// DSP web worker (runs the analysis off the main thread) + its wire protocol.
// `worker_entry` is the entry point of the worker binary (`src/bin/dsp_worker.rs`).
#[cfg(target_arch = "wasm32")]
pub mod worker;
#[cfg(any(test, target_arch = "wasm32"))]
mod worker_proto;

// Kept on purpose: one name, two platform engines — a cfg fork, not a hidden origin.
#[cfg(not(target_arch = "wasm32"))]
pub use native::imp::AudioEngine;
#[cfg(target_arch = "wasm32")]
pub use wasm::AudioEngine;
