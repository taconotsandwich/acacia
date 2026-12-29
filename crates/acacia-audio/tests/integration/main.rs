//! Browser and device workloads for audio.

#[path = "../support/wait.rs"]
mod workloads;

mod audio_web;
mod audio_web_input;
mod audio_web_output;
#[cfg(not(target_arch = "wasm32"))]
mod midi_output;
#[cfg(not(target_arch = "wasm32"))]
mod mobile_benchmark;
