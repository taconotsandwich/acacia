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

pub(crate) fn status_from_audio_error(
    error: crate::AudioError,
) -> acacia_scripting_core::StatusCode {
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::error_buffer::set_last_error;

    let status = match &error {
        crate::AudioError::CommandQueueFull
        | crate::AudioError::NoVoiceSlot
        | crate::AudioError::MemoryBudget { .. } => StatusCode::PoolFull,
        crate::AudioError::Io(_)
        | crate::AudioError::UnsupportedFormat(_)
        | crate::AudioError::Decode(_)
        | crate::AudioError::SeekOutOfRange { .. }
        | crate::AudioError::InvalidBus(_)
        | crate::AudioError::InvalidEvent(_)
        | crate::AudioError::InvalidGraph(_)
        | crate::AudioError::InvalidClipMetadata
        | crate::AudioError::TooManyChannels { .. }
        | crate::AudioError::SampleRateRatioExceeded { .. }
        | crate::AudioError::InvalidParameter { .. }
        | crate::AudioError::Device(_)
        | crate::AudioError::DeviceLost(_)
        | crate::AudioError::InputPermission(_) => StatusCode::InvalidArgument,
    };
    set_last_error(&error.to_string());
    status
}

mod ambisonics;
mod geometry;
pub use geometry::*;
mod banks;
mod memory;
pub use memory::*;
mod reverb_zones;
pub use banks::*;
pub use reverb_zones::*;
mod bus_cost;
pub use ambisonics::*;
mod channels;
pub use channels::*;
mod voice_mix;
pub use voice_mix::*;
mod modulation;
pub use modulation::*;
mod modulator_control;
pub use modulator_control::*;
mod clip_metadata;
pub use clip_metadata::*;
mod automation;
pub use bus_cost::*;
mod preset;
pub use automation::*;
pub use preset::{
    acacia_audio_bus_apply_preset, acacia_audio_bus_get_preset_error,
    acacia_audio_bus_get_preset_load_state, acacia_audio_voice_apply_preset,
    acacia_audio_voice_get_preset_error, acacia_audio_voice_get_preset_load_state,
};
mod routing;
pub use routing::*;
mod status;
pub use status::*;
mod backends;
mod devices;
pub use backends::*;
pub use devices::*;
mod midi;
pub use midi::*;
mod device_changes;
pub use device_changes::*;
mod concurrency_notices;
pub use concurrency_notices::*;
mod buffering;
mod output;
pub use output::*;
mod granular;
mod source_graph;
mod source_graph_composition;
mod source_graph_playback;
pub use source_graph::*;
pub use source_graph_composition::*;
pub use source_graph_playback::*;
mod input;
mod input_processing;
mod oscillator;
mod stream_buffers;
pub use stream_buffers::*;
mod pcm;
mod pcm_stream;
pub use granular::*;
pub use oscillator::*;
pub use pcm_stream::*;
mod file_recording;
mod recording;
pub use file_recording::*;
pub use input::*;
pub use input_processing::*;
pub use pcm::*;
mod analysis;
pub use analysis::*;
mod analysis_read;
mod constant_q;
pub use constant_q::*;
mod envelope;
pub use envelope::*;
mod onset;
pub use onset::*;
mod offline;
pub use offline::*;
mod capture;
pub use capture::*;
mod transport;
pub use transport::*;
mod time_stretch;
pub use time_stretch::*;
mod monitor;
pub use monitor::*;
mod processors;
pub use processors::*;
mod effects;
pub use effects::*;
mod clock;
mod schedule;
pub use schedule::*;
mod event;
pub use event::*;
mod notices;
pub use notices::*;
mod snapshots;
pub use snapshots::*;
mod discovery;
mod inspection;
pub use inspection::*;
mod command_capture;
pub use command_capture::*;
mod live_update;
pub use live_update::*;
mod placement;
mod spatial;
pub use placement::*;
mod value;
pub use clock::*;
pub use discovery::*;
pub use spatial::{
    acacia_audio_voice_get_listener_occlusion, acacia_audio_voice_set_cone,
    acacia_audio_voice_set_listener_occlusion, acacia_audio_voice_set_occlusion,
};

mod attenuation;
mod options;
pub use options::FfiAudioPlayOptions;
pub(crate) use options::{marker_positions, resolve_play_options};

mod clip;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) use clip::resolve_audio_clip_asset;
pub(crate) use clip::resolve_audio_clip_handle;
pub use clip::{acacia_audio_clip_buffered, acacia_audio_clip_generated};
pub use recording::*;

mod playback;
pub use playback::acacia_audio_play;
#[cfg(feature = "dimension-3d")]
pub use playback::acacia_audio_play_at;
#[cfg(feature = "dimension-2d")]
pub use playback::acacia_audio_play_at_2d;

mod global;
pub use global::{
    acacia_audio_get_dsp_time, acacia_audio_get_master_volume, acacia_audio_get_paused,
    acacia_audio_get_speed_of_sound, acacia_audio_set_default_spatializer,
    acacia_audio_set_master_volume, acacia_audio_set_paused, acacia_audio_set_speed_of_sound,
};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod listener;
mod listeners;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use listener::*;
pub use listeners::{
    acacia_audio_get_listener, acacia_audio_get_listeners, acacia_audio_set_listener,
    acacia_audio_voice_get_listeners, acacia_audio_voice_set_listeners,
};

mod mixer;
pub use mixer::{
    acacia_audio_mixer_get_bus_muted, acacia_audio_mixer_get_bus_paused,
    acacia_audio_mixer_get_bus_soloed, acacia_audio_mixer_get_bus_volume,
    acacia_audio_mixer_get_latency_compensation, acacia_audio_mixer_set_bus_muted,
    acacia_audio_mixer_set_bus_paused, acacia_audio_mixer_set_bus_soloed,
    acacia_audio_mixer_set_bus_volume, acacia_audio_mixer_set_latency_compensation,
};

mod voice;
pub use voice::{
    acacia_audio_voice_get_pan, acacia_audio_voice_get_playback_rate,
    acacia_audio_voice_get_position, acacia_audio_voice_get_state,
    acacia_audio_voice_get_tape_speed, acacia_audio_voice_get_volume,
    acacia_audio_voice_is_finished, acacia_audio_voice_key_off, acacia_audio_voice_pause,
    acacia_audio_voice_resume, acacia_audio_voice_set_pan, acacia_audio_voice_set_playback_rate,
    acacia_audio_voice_set_tape_speed, acacia_audio_voice_set_volume, acacia_audio_voice_stop,
};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod source;
#[cfg(feature = "dimension-2d")]
pub use source::{
    acacia_audio_source2d_add, acacia_audio_source2d_clear_sound, acacia_audio_source2d_get,
    acacia_audio_source2d_has_sound, acacia_audio_source2d_pause_all, acacia_audio_source2d_play,
    acacia_audio_source2d_resume_all, acacia_audio_source2d_set, acacia_audio_source2d_set_sound,
    acacia_audio_source2d_stop_all,
};
#[cfg(feature = "dimension-3d")]
pub use source::{
    acacia_audio_source3d_add, acacia_audio_source3d_clear_sound, acacia_audio_source3d_get,
    acacia_audio_source3d_has_sound, acacia_audio_source3d_pause_all, acacia_audio_source3d_play,
    acacia_audio_source3d_resume_all, acacia_audio_source3d_set, acacia_audio_source3d_set_sound,
    acacia_audio_source3d_stop_all,
};

mod exports;
pub use exports::{DOMAIN_FFI_EXPORTS, retain_domain_ffi_exports};

#[cfg(feature = "dimension-2d")]
pub use source::{
    acacia_audio_source2d_get_attenuation_curve, acacia_audio_source2d_set_attenuation,
};

#[cfg(feature = "dimension-3d")]
pub use source::{
    acacia_audio_source3d_get_attenuation_curve, acacia_audio_source3d_set_attenuation,
};
