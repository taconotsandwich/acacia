//! The audio domain's C ABI surface.
//!
//! Every `#[unsafe(no_mangle)]` entry point the managed side calls to drive playback,
//! voices, buses, listeners and audio sources lives here, next to the types it
//! operates on. The export registry in the exports module keeps the
//! symbols alive through a link that would otherwise garbage-collect them.

/// The value bool-returning entry points return when they cannot answer.
///
/// `0` and `1` are the honest answers, so failures need a third value; the
/// managed side reads anything else as "the call failed, read the error
/// buffer".
pub const FFI_ERROR_BOOL: u8 = 255;
use acacia_audio_core::ffi::{channels, status_from_audio_error, value};
pub(crate) use clip::resolve_audio_clip_handle;
pub(crate) use options::{marker_positions, resolve_play_options};

pub mod types;

pub mod concurrency;

pub mod ambisonics;

pub mod geometry;

pub mod banks;

pub mod memory;

pub mod reverb_zones;

pub mod bus_cost;

pub mod voice_mix;

pub mod modulation;

pub mod clip_metadata;

pub mod automation;

pub mod preset;

pub mod routing;

pub mod status;

pub mod backends;

pub mod devices;

pub mod midi;

pub mod output;

pub mod granular;

pub mod source_graph;

pub mod source_graph_composition;

pub mod source_graph_playback;

pub mod input;

pub mod input_processing;

pub mod oscillator;

pub mod stream_buffers;

pub mod pcm;

pub mod pcm_stream;

pub mod file_recording;

pub mod recording;

pub mod analysis;

pub mod analysis_read;

pub mod constant_q;

pub mod envelope;

pub mod onset;

pub mod offline;

pub mod capture;

pub mod transport;

pub mod time_stretch;

pub mod monitor;

pub mod processors;

pub mod effects;

pub mod clock;

pub mod schedule;

pub mod discovery;

pub mod command_capture;

pub mod placement;

pub mod spatial;

pub mod attenuation;

pub mod options;

pub mod clip;

pub mod playback;

pub mod global;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod listener;

pub mod listeners;

pub mod mixer;

pub mod voice;

pub mod concurrency_notices;

mod surface;
pub use surface::*;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod source_data;
