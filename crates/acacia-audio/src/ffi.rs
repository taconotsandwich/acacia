//! The audio domain's C ABI surface.
//!
//! Every `#[unsafe(no_mangle)]` entry point the managed side calls to drive playback,
//! voices, buses, listeners and audio sources lives here, next to the types it
//! operates on. The table at the bottom of this module is what keeps the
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
        crate::AudioError::CommandQueueFull | crate::AudioError::NoVoiceSlot => {
            StatusCode::PoolFull
        }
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

mod bus_cost;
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
pub use preset::acacia_audio_voice_apply_preset;
mod routing;
pub use routing::*;
mod status;
pub use status::*;
mod devices;
pub use devices::*;
mod device_changes;
pub use device_changes::*;
mod concurrency_notices;
pub use concurrency_notices::*;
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
mod recording;
pub use input::*;
pub use input_processing::*;
pub use pcm::*;
mod analysis;
pub use analysis::*;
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
mod placement;
mod spatial;
pub use placement::*;
mod value;
pub use clock::*;
pub use discovery::*;
pub use spatial::{acacia_audio_voice_set_cone, acacia_audio_voice_set_occlusion};

mod options;
pub use options::FfiAudioPlayOptions;
pub(crate) use options::{marker_positions, resolve_play_options};

mod clip;
pub use clip::acacia_audio_clip_generated;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) use clip::resolve_audio_clip_asset;
pub(crate) use clip::resolve_audio_clip_handle;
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
#[cfg(feature = "dimension-2d")]
pub use listener::{acacia_audio_listener2d_get_volume, acacia_audio_listener2d_set_volume};
#[cfg(feature = "dimension-3d")]
pub use listener::{acacia_audio_listener3d_get_volume, acacia_audio_listener3d_set_volume};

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

acacia_scripting_core::domain_ffi_exports! {
    domain: "audio",
    exports: [
        acacia_audio_plugin_load,
        acacia_audio_plugin_unload,
        acacia_audio_plugin_get_count,
        acacia_audio_plugin_get_at,
        acacia_audio_plugin_get_name,
        acacia_audio_plugin_get_path,
        acacia_audio_plugin_get_processor_count,
        acacia_audio_plugin_get_processor_at,
        acacia_audio_processor_register_dsp,
        acacia_audio_processor_register_spatializer,
        acacia_audio_processor_unregister,
        acacia_audio_processor_get_count,
        acacia_audio_processor_get_info,
        acacia_audio_processor_get_at,
        acacia_audio_processor_find,
        acacia_audio_processor_get_name,
        acacia_audio_bus_add_processor,
        acacia_audio_voice_add_processor,
        acacia_audio_processor_get_param_info,
        acacia_audio_processor_get_param_name,
        acacia_audio_processor_get_param_data_default,
        acacia_audio_source_graph_prepare,
        acacia_audio_source_graph_release,
        acacia_audio_graph_replace,
        acacia_audio_graph_replacement_state,
        acacia_audio_play_source_graph,
        acacia_audio_play_source_graph_at,
        acacia_audio_play_source_graph_attached,
        acacia_audio_graph_set_float,
        acacia_audio_graph_set_integer,
        acacia_audio_graph_set_boolean,
        acacia_audio_graph_trigger,
        acacia_audio_source_graph_validate,
        acacia_audio_source_graph_compose,
        acacia_audio_source_graph_preset,
        acacia_audio_source_graph_create,
        acacia_audio_source_graph_read,
        acacia_audio_play_granular,
        acacia_audio_play_granular_at,
        acacia_audio_play_granular_attached,
        acacia_audio_voice_set_granular,
        acacia_audio_voice_get_granular,
        acacia_audio_voice_seek_granular,
        acacia_audio_voice_get_granular_status,
        acacia_audio_play_oscillator,
        acacia_audio_get_stream_buffers,
        acacia_audio_mixer_get_bus_soloed,
        acacia_audio_mixer_get_bus_cost,
        acacia_audio_clip_get_cue_count,
        acacia_audio_clip_get_loop_count,
        acacia_audio_clip_get_cue,
        acacia_audio_clip_get_cue_text,
        acacia_audio_clip_get_loop,
        acacia_audio_mixer_set_bus_soloed,
        acacia_audio_set_stream_buffers,
        acacia_audio_play_oscillator_at,
        acacia_audio_play_oscillator_attached,
        acacia_audio_voice_set_oscillator,
        acacia_audio_bus_set_modulator,
        acacia_audio_bus_get_modulator,
        acacia_audio_voice_set_modulator,
        acacia_audio_get_modulation_latency_frames,
        acacia_audio_event_set_modulator,
        acacia_audio_event_get_effect_count,
        acacia_audio_event_get_effect_type,
        acacia_audio_event_get_effect_param,
        acacia_audio_event_set_effect_param,
        acacia_audio_event_get_effect_bypass,
        acacia_audio_event_set_effect_bypass,
        acacia_audio_event_set_send,
        acacia_audio_event_get_send,
        acacia_audio_event_remove_send,
        acacia_audio_event_get_modulator,
        acacia_audio_voice_get_modulator,
        acacia_audio_modulator_get,
        acacia_audio_modulator_remove,
        acacia_audio_modulator_restart,
        acacia_audio_modulator_release,
        acacia_audio_voice_get_oscillator,
        acacia_audio_pcm_stream_open,
        acacia_audio_pcm_stream_write,
        acacia_audio_pcm_stream_get_status,
        acacia_audio_pcm_stream_flush,
        acacia_audio_pcm_stream_finish,
        acacia_audio_pcm_stream_release,
        acacia_audio_automation_schedule,
        acacia_audio_automation_replace,
        acacia_audio_automation_get_points,
        acacia_audio_automation_add_point,
        acacia_audio_automation_remove_points,
        acacia_audio_automation_cancel,
        acacia_audio_clip_generated,
        acacia_audio_get_diagnostics,
        acacia_audio_get_web_autoplay_resumed,
        acacia_audio_devices_count,
        acacia_audio_device_change_get,
        acacia_audio_device_change_get_device,
        acacia_audio_device_change_get_device_text,
        acacia_audio_devices_get,
        acacia_audio_devices_get_id,
        acacia_audio_devices_get_name,
        acacia_audio_devices_get_generation,
        acacia_audio_devices_refresh,
        acacia_audio_devices_watch,
        acacia_audio_devices_unwatch,
        acacia_audio_devices_is_watching,
        acacia_audio_get_output_format,
        acacia_audio_get_session_state,
        acacia_audio_get_session_error,
        acacia_audio_resume_session,
        acacia_audio_get_mix_format,
        acacia_audio_get_output_device_id,
        acacia_audio_get_output_device_name,
        acacia_audio_get_output_error,
        acacia_audio_output_device_selection_supported,
        acacia_audio_switch_output_device,
        acacia_audio_input_get_permission,
        acacia_audio_input_request_permission,
        acacia_audio_input_open,
        acacia_audio_input_stop,
        acacia_audio_input_release,
        acacia_audio_input_close_all,
        acacia_audio_input_get_permission_error,
        acacia_audio_input_is_capturing,
        acacia_audio_input_get_format,
        acacia_audio_input_get_device_id,
        acacia_audio_input_get_device_name,
        acacia_audio_input_available_frames,
        acacia_audio_input_read,
        acacia_audio_input_get_position,
        acacia_audio_input_get_diagnostics,
        acacia_audio_input_get_error,
        acacia_audio_input_monitor,
        acacia_audio_input_stop_monitor,
        acacia_audio_input_get_monitor_voice,
        acacia_audio_input_get_monitor_drift,
        acacia_audio_input_get_processing_capabilities,
        acacia_audio_input_get_processing_status,
        acacia_audio_mixer_start_recording,
        acacia_audio_voice_start_recording,
        acacia_audio_input_start_recording,
        acacia_audio_recording_get_format,
        acacia_audio_recording_get_status,
        acacia_audio_recording_set_paused,
        acacia_audio_recording_stop,
        acacia_audio_recording_finish,
        acacia_audio_recording_release,
        acacia_audio_mixer_subscribe_pcm,
        acacia_audio_voice_subscribe_pcm,
        acacia_audio_input_subscribe_pcm,
        acacia_audio_pcm_read,
        acacia_audio_pcm_get_format,
        acacia_audio_pcm_get_status,
        acacia_audio_pcm_stop,
        acacia_audio_pcm_release,
        acacia_audio_mixer_start_spectrum,
        acacia_audio_mixer_stop_spectrum,
        acacia_audio_mixer_is_spectrum_running,
        acacia_audio_mixer_read_spectrum,
        acacia_audio_mixer_start_constant_q,
        acacia_audio_mixer_start_envelope,
        acacia_audio_mixer_start_onset,
        acacia_audio_analysis_create,
        acacia_audio_analysis_step,
        acacia_audio_analysis_get_progress,
        acacia_audio_analysis_get_error,
        acacia_audio_analysis_release,
        acacia_audio_analysis_get_loudness,
        acacia_audio_analysis_get_envelope,
        acacia_audio_analysis_get_onset,
        acacia_audio_analysis_poll_onset,
        acacia_audio_analysis_read_spectrum,
        acacia_audio_analysis_read_constant_q,
        acacia_audio_analysis_read_loudness_histogram,
        acacia_audio_mixer_stop_onset,
        acacia_audio_mixer_reset_onset,
        acacia_audio_mixer_is_onset_running,
        acacia_audio_mixer_get_onset,
        acacia_audio_mixer_poll_onset,
        acacia_audio_mixer_stop_envelope,
        acacia_audio_mixer_reset_envelope,
        acacia_audio_mixer_is_envelope_running,
        acacia_audio_mixer_get_envelope,
        acacia_audio_mixer_stop_constant_q,
        acacia_audio_mixer_is_constant_q_running,
        acacia_audio_mixer_read_constant_q,
        acacia_audio_mixer_start_loudness,
        acacia_audio_mixer_stop_loudness,
        acacia_audio_mixer_is_loudness_running,
        acacia_audio_mixer_reset_loudness,
        acacia_audio_mixer_get_loudness,
        acacia_audio_mixer_read_loudness_histogram,
        acacia_audio_mixer_start_capture,
        acacia_audio_mixer_set_capture_paused,
        acacia_audio_mixer_stop_capture,
        acacia_audio_mixer_is_capture_running,
        acacia_audio_mixer_get_capture_status,
        acacia_audio_mixer_get_capture_error,
        acacia_audio_snapshot_register,
        acacia_audio_snapshot_activate,
        acacia_audio_snapshot_deactivate,
        acacia_audio_snapshot_is_active,
        acacia_audio_snapshot_get_name,
        acacia_audio_snapshot_get_fade_in,
        acacia_audio_snapshot_get_fade_out,
        acacia_audio_poll_notices,
        acacia_audio_event_get_marker_name,
        acacia_audio_event_create,
        acacia_audio_configure_concurrency,
        acacia_audio_concurrency_decision_get,
        acacia_audio_concurrency_decision_get_name,
        acacia_audio_concurrency_get_diagnostics,
        acacia_audio_get_concurrency,
        acacia_audio_remove_concurrency,
        acacia_audio_event_get_concurrency_owner,
        acacia_audio_event_set_concurrency_owner,
        acacia_audio_event_start,
        acacia_audio_event_trigger_transition,
        acacia_audio_event_get_transition_status,
        acacia_audio_event_cancel_transition,
        acacia_audio_event_stop,
        acacia_audio_event_key_off,
        acacia_audio_event_pause,
        acacia_audio_event_resume,
        acacia_audio_event_release,
        acacia_audio_event_is_released,
        acacia_audio_event_is_runtime_owned,
        acacia_audio_event_get_state,
        acacia_audio_event_get_child,
        acacia_audio_event_get_parent,
        acacia_audio_event_get_inherit_parameters,
        acacia_audio_event_get_snapshot_intensity,
        acacia_audio_event_set_snapshot_intensity,
        acacia_audio_event_set_inherit_parameters,
        acacia_audio_event_get_bus,
        acacia_audio_event_get_inherit_bus,
        acacia_audio_event_set_inherit_bus,
        acacia_audio_event_get_asset_reference,
        acacia_audio_event_get_paused,
        acacia_audio_event_get_volume,
        acacia_audio_event_set_volume,
        acacia_audio_event_get_playback_rate,
        acacia_audio_event_set_playback_rate,
        acacia_audio_event_get_timeline_position,
        acacia_audio_event_set_timeline_position,
        acacia_audio_event_get_error,
        acacia_audio_event_set_programmer_clip,
        acacia_audio_event_set_parameter,
        acacia_audio_event_get_parameter,
        acacia_audio_set_global_parameter,
        acacia_audio_get_global_parameter,
        acacia_audio_event_set_parameter_label,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_event_set_position2d,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_event_set_position3d,
        acacia_audio_event_attach,
        acacia_audio_clock_get_bpm,
        acacia_audio_clock_get_ticks_per_quarter_note,
        acacia_audio_clock_schedule_beat,
        acacia_audio_clock_schedule_quantized,
        acacia_audio_schedule_read,
        acacia_audio_schedule_release,
        acacia_audio_clock_set_ticks_per_quarter_note,
        acacia_audio_clock_set_bpm,
        acacia_audio_clock_get_signature,
        acacia_audio_clock_set_signature,
        acacia_audio_clock_get_beat,
        acacia_audio_clock_get_bar,
        acacia_audio_clock_quantize,
        acacia_audio_clock_subscribe_subdivision,
        acacia_audio_clock_unsubscribe_subdivision,
        acacia_audio_clock_get_subdivisions,
        acacia_audio_clock_get_dropped_notices,
        acacia_audio_clock_get_output_latency_frames,
        acacia_audio_clock_get_output_latency_seconds,

        acacia_audio_voice_set_cone,
        acacia_audio_voice_set_occlusion,
        acacia_audio_bus_set_send,
        acacia_audio_bus_get_send,
        acacia_audio_bus_remove_send,
        acacia_audio_bus_set_sidechain,
        acacia_audio_bus_clear_sidechain,

        acacia_audio_bus_add_effect,
        acacia_audio_voice_add_effect,
        acacia_audio_voice_apply_preset,
        acacia_audio_voice_set_send,
        acacia_audio_voice_get_send,
        acacia_audio_voice_remove_send,
        acacia_audio_voice_get_effect,
        acacia_audio_voice_get_effect_count,
        acacia_audio_bus_get_effect,
        acacia_audio_effect_get_position,
        acacia_audio_effect_move,
        acacia_audio_effect_remove,
        acacia_audio_effect_set_param,
        acacia_audio_effect_get_param,
        acacia_audio_effect_get_param_count,
        acacia_audio_effect_get_param_info,
        acacia_audio_effect_get_param_name,
        acacia_audio_effect_set_param_int,
        acacia_audio_effect_get_param_int,
        acacia_audio_effect_set_param_bool,
        acacia_audio_effect_get_param_bool,
        acacia_audio_effect_set_param_data,
        acacia_audio_effect_get_param_data,
        acacia_audio_effect_set_bypass,
        acacia_audio_effect_get_bypass,
        acacia_audio_bus_get_effect_count,
        acacia_audio_effect_get_type,
        acacia_audio_effect_set_impulse_response,
        acacia_audio_effect_get_load_state,
        acacia_audio_effect_get_error,
        acacia_audio_effect_get_cost,
        acacia_audio_effect_get_latency_frames,
        acacia_audio_bus_get_effect_latency_frames,
        acacia_audio_voice_get_effect_latency_frames,

        acacia_audio_mixer_get_bus_count,
        acacia_audio_mixer_get_bus_at,
        acacia_audio_mixer_get_bus_info,
        acacia_audio_mixer_get_bus_path,
        acacia_audio_mixer_find_bus,
        acacia_audio_mixer_get_bus_meter,
        acacia_audio_vca_count,
        acacia_audio_vca_find,
        acacia_audio_vca_get_name,
        acacia_audio_vca_get_volume,
        acacia_audio_vca_set_volume,
        acacia_audio_get_dsp_time,
        acacia_audio_get_master_volume,
        acacia_audio_get_paused,
        acacia_audio_get_speed_of_sound,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_listener2d_get_volume,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_listener2d_set_volume,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_listener3d_get_volume,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_listener3d_set_volume,
        acacia_audio_mixer_get_bus_muted,
        acacia_audio_mixer_get_bus_paused,
        acacia_audio_mixer_get_bus_volume,
        acacia_audio_mixer_set_bus_muted,
        acacia_audio_mixer_set_bus_paused,
        acacia_audio_mixer_set_bus_volume,
        acacia_audio_mixer_set_latency_compensation,
        acacia_audio_mixer_get_latency_compensation,
        acacia_audio_play,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_play_at,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_play_at_2d,
        acacia_audio_set_master_volume,
        acacia_audio_set_paused,
        acacia_audio_set_default_spatializer,
        acacia_audio_set_speed_of_sound,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_add,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_clear_sound,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_get,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_has_sound,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_pause_all,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_play,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_resume_all,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_set,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_set_sound,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_source2d_stop_all,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_add,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_clear_sound,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_get,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_has_sound,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_pause_all,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_play,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_resume_all,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_set,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_set_sound,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_source3d_stop_all,
        acacia_audio_voice_get_pan,
        acacia_audio_voice_monitor_acquire,
        acacia_audio_voice_monitor_release,
        acacia_audio_voice_monitor_read,
        acacia_audio_voice_monitor_poll_marker,
        acacia_audio_voice_get_playback_rate,
        acacia_audio_voice_get_time_stretch,
        acacia_audio_event_get_time_stretch,
        acacia_audio_event_set_time_stretch,
        acacia_audio_event_set_tempo,
        acacia_audio_event_set_transpose_semitones,
        acacia_audio_voice_get_time_stretch_lookahead,
        acacia_audio_voice_get_position,
        acacia_audio_voice_get_state,
        acacia_audio_voice_get_volume,
        acacia_audio_voice_is_finished,
        acacia_audio_voice_pause,
        acacia_audio_voice_key_off,
        #[cfg(feature = "dimension-3d")]
        acacia_audio_voice_set_position3d,
        #[cfg(feature = "dimension-2d")]
        acacia_audio_voice_set_position2d,
        acacia_audio_voice_attach,
        acacia_audio_voice_resume,
        acacia_audio_voice_set_pan,
        acacia_audio_voice_set_playback_rate,
        acacia_audio_voice_set_tempo,
        acacia_audio_voice_set_transpose_semitones,
        acacia_audio_voice_set_time_stretch,
        acacia_audio_voice_set_tape_speed,
        acacia_audio_voice_get_tape_speed,
        acacia_audio_voice_set_volume,
        acacia_audio_voice_stop,
        acacia_audio_voice_seek,
        acacia_audio_voice_set_loop_region,
        acacia_audio_voice_get_loop_region,
        acacia_audio_voice_set_looping,
        acacia_audio_voice_get_looping,
        acacia_audio_voice_stop_at,
    ],
}
