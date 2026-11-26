//! FFI-surface tests for the audio domain.
//!
//! Each module here names the source module it covers. The target requires
//! both dimensions, so the listener and source entry points of each compile.

#[path = "../support/wait.rs"]
mod workloads;

mod ambisonic_voice;
#[cfg(all(feature = "convolution", not(target_arch = "wasm32")))]
mod audio_parameters;
mod audio_web;
mod audio_web_input;
mod audio_web_output;
mod automation;
mod automation_effects;
mod automation_sends;
mod automation_transpose;
mod banks;
mod clip;
mod clock;
#[cfg(feature = "convolution")]
mod convolution;
mod discovery;
mod effects;
mod events;
mod geometry;
mod global;
mod granular;
mod inspection;
mod listener;
mod live_update;
mod memory;
mod midi;
mod midi_bank;
mod midi_devices;
mod midi_file;
#[cfg(not(target_arch = "wasm32"))]
mod midi_output;
mod midi_sampler;
mod mixer;
mod monitor;
mod multiband;
mod oscillator;
mod placement;
mod playback;
mod preset;
mod reverb_zones;
mod routing;
mod schedule;
mod snapshots;
mod source;
mod source_attenuation;
mod source_graph;
mod source_graph_composition;
#[cfg(feature = "test-support")]
mod source_graph_replacement;
mod spatial;
mod spatializer;
mod stream_buffers;
mod support;
mod tape;
mod transport;
mod voice;
mod voice_mix;
