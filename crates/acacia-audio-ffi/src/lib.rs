//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

mod channels;
mod component_probe;
pub mod conversions;

pub mod ffi_types {
    use acacia_scripting_core::FfiEntity;

    include!("ffi_types_audio.rs");
}
pub mod device;
pub mod events;
mod loaded_asset;
mod value;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

pub use channels::{
    acacia_audio_layout_from_wave_mask, acacia_audio_layout_get_wave_mask, acacia_audio_layout_validate,
    acacia_audio_mix_matrix_default, acacia_audio_mix_matrix_process,
};
pub use device::ambisonics::{
    acacia_audio_ambisonic_conversion_matrix, acacia_audio_ambisonic_decoding_matrix,
    acacia_audio_ambisonic_encoding_matrix, acacia_audio_ambisonic_rotation_matrix,
    acacia_audio_voice_get_ambisonic_options, acacia_audio_voice_set_ambisonic_rotation,
};
pub use device::analysis::{
    acacia_audio_mixer_get_loudness, acacia_audio_mixer_is_loudness_running, acacia_audio_mixer_is_spectrum_running,
    acacia_audio_mixer_read_loudness_histogram, acacia_audio_mixer_read_spectrum, acacia_audio_mixer_reset_loudness,
    acacia_audio_mixer_start_loudness, acacia_audio_mixer_start_spectrum, acacia_audio_mixer_stop_loudness,
    acacia_audio_mixer_stop_spectrum,
};
pub use device::automation::{
    acacia_audio_automation_add_point, acacia_audio_automation_cancel, acacia_audio_automation_get_points,
    acacia_audio_automation_remove_points, acacia_audio_automation_replace, acacia_audio_automation_schedule,
};
pub use device::backends::acacia_audio_backends_list;
pub use device::banks::{
    acacia_audio_bank_asset_reference, acacia_audio_bank_create, acacia_audio_bank_get_asset,
    acacia_audio_bank_get_asset_kind, acacia_audio_bank_get_asset_names, acacia_audio_bank_get_info,
    acacia_audio_bank_get_name, acacia_audio_bank_insert_asset, acacia_audio_bank_list, acacia_audio_bank_load_bytes,
    acacia_audio_bank_load_file, acacia_audio_bank_release_lease, acacia_audio_bank_remove_asset,
    acacia_audio_bank_retain, acacia_audio_bank_set_pinned, acacia_audio_bank_trim, acacia_audio_bank_unload,
    acacia_audio_clip_get_frames, acacia_audio_clip_sample_bytes,
};
pub use device::bus_cost::{
    acacia_audio_mixer_get_bus_cost, acacia_audio_mixer_reset_bus_cost, acacia_audio_mixer_reset_costs,
};
pub use device::capture::{
    acacia_audio_mixer_get_capture_error, acacia_audio_mixer_get_capture_status, acacia_audio_mixer_is_capture_running,
    acacia_audio_mixer_set_capture_paused, acacia_audio_mixer_start_capture, acacia_audio_mixer_stop_capture,
};
pub use device::clip::{acacia_audio_clip_buffered, acacia_audio_clip_generated};
pub use device::clip_metadata::{
    acacia_audio_clip_get_ambisonic_format, acacia_audio_clip_get_cue, acacia_audio_clip_get_cue_count,
    acacia_audio_clip_get_cue_text, acacia_audio_clip_get_loop, acacia_audio_clip_get_loop_count,
    acacia_audio_clip_get_speaker_layout, acacia_audio_clip_with_ambisonic_format,
    acacia_audio_clip_with_speaker_layout,
};
pub use device::clock::{
    acacia_audio_clock_get_bar, acacia_audio_clock_get_beat, acacia_audio_clock_get_bpm,
    acacia_audio_clock_get_output_latency_frames, acacia_audio_clock_get_output_latency_seconds,
    acacia_audio_clock_get_signature, acacia_audio_clock_get_subdivisions,
    acacia_audio_clock_get_ticks_per_quarter_note, acacia_audio_clock_quantize, acacia_audio_clock_set_bpm,
    acacia_audio_clock_set_signature, acacia_audio_clock_set_ticks_per_quarter_note,
    acacia_audio_clock_subscribe_subdivision, acacia_audio_clock_unsubscribe_subdivision,
};
pub use device::command_capture::{
    acacia_audio_command_capture_release, acacia_audio_command_capture_snapshot, acacia_audio_command_capture_start,
    acacia_audio_command_capture_stop, acacia_audio_command_log_import, acacia_audio_command_log_read,
    acacia_audio_command_log_release, acacia_audio_command_log_size, acacia_audio_command_replay_create,
    acacia_audio_command_replay_export_capture, acacia_audio_command_replay_get_envelope,
    acacia_audio_command_replay_get_loudness, acacia_audio_command_replay_get_onset,
    acacia_audio_command_replay_get_pcm_format, acacia_audio_command_replay_get_pcm_status,
    acacia_audio_command_replay_get_progress, acacia_audio_command_replay_get_recording_status,
    acacia_audio_command_replay_poll_onset, acacia_audio_command_replay_read_constant_q,
    acacia_audio_command_replay_read_loudness_histogram, acacia_audio_command_replay_read_pcm,
    acacia_audio_command_replay_read_spectrum, acacia_audio_command_replay_release, acacia_audio_command_replay_render,
    acacia_audio_command_replay_take_recording,
};
pub use device::concurrency_notices::acacia_audio_concurrency_get_diagnostics;
pub use device::constant_q::{
    acacia_audio_mixer_is_constant_q_running, acacia_audio_mixer_read_constant_q, acacia_audio_mixer_start_constant_q,
    acacia_audio_mixer_stop_constant_q,
};
pub use device::devices::{
    acacia_audio_devices_count, acacia_audio_devices_get, acacia_audio_devices_get_generation,
    acacia_audio_devices_get_id, acacia_audio_devices_get_name, acacia_audio_devices_is_watching,
    acacia_audio_devices_refresh, acacia_audio_devices_unwatch, acacia_audio_devices_watch,
};
pub use device::discovery::{
    acacia_audio_mixer_find_bus, acacia_audio_mixer_get_bus_at, acacia_audio_mixer_get_bus_count,
    acacia_audio_mixer_get_bus_info, acacia_audio_mixer_get_bus_meter, acacia_audio_mixer_get_bus_path,
    acacia_audio_vca_count, acacia_audio_vca_find, acacia_audio_vca_get_name, acacia_audio_vca_get_volume,
    acacia_audio_vca_set_volume,
};
pub use device::effects::{
    acacia_audio_bus_add_effect, acacia_audio_bus_get_effect, acacia_audio_bus_get_effect_count,
    acacia_audio_bus_get_effect_latency_frames, acacia_audio_effect_get_bypass, acacia_audio_effect_get_cost,
    acacia_audio_effect_get_error, acacia_audio_effect_get_kind, acacia_audio_effect_get_latency_frames,
    acacia_audio_effect_get_load_state, acacia_audio_effect_get_param, acacia_audio_effect_get_param_bool,
    acacia_audio_effect_get_param_count, acacia_audio_effect_get_param_data, acacia_audio_effect_get_param_info,
    acacia_audio_effect_get_param_int, acacia_audio_effect_get_param_name, acacia_audio_effect_get_position,
    acacia_audio_effect_get_sidechain, acacia_audio_effect_remove, acacia_audio_effect_reset_cost,
    acacia_audio_effect_set_bypass, acacia_audio_effect_set_impulse_response, acacia_audio_effect_set_param,
    acacia_audio_effect_set_param_bool, acacia_audio_effect_set_param_data, acacia_audio_effect_set_param_int,
    acacia_audio_effect_set_sidechain, acacia_audio_voice_add_effect, acacia_audio_voice_get_effect,
    acacia_audio_voice_get_effect_count, acacia_audio_voice_get_effect_latency_frames,
};
pub use device::envelope::{
    acacia_audio_mixer_get_envelope, acacia_audio_mixer_is_envelope_running, acacia_audio_mixer_reset_envelope,
    acacia_audio_mixer_start_envelope, acacia_audio_mixer_stop_envelope,
};
pub use device::file_recording::{
    acacia_audio_file_recording_finish, acacia_audio_file_recording_get_error, acacia_audio_file_recording_get_format,
    acacia_audio_file_recording_get_status, acacia_audio_file_recording_release, acacia_audio_file_recording_stop,
    acacia_audio_input_start_file_recording,
};
pub use device::geometry::{acacia_audio_voice_get_geometry_occlusion, acacia_audio_voice_set_geometry_occlusion};
pub use device::global::{
    acacia_audio_get_dsp_time, acacia_audio_get_master_volume, acacia_audio_get_paused,
    acacia_audio_get_speed_of_sound, acacia_audio_set_default_spatializer, acacia_audio_set_master_volume,
    acacia_audio_set_paused, acacia_audio_set_speed_of_sound,
};
pub use device::granular::{
    acacia_audio_play_granular, acacia_audio_voice_get_granular, acacia_audio_voice_get_granular_status,
    acacia_audio_voice_seek_granular, acacia_audio_voice_set_granular,
};
pub use device::input::{
    acacia_audio_input_available_frames, acacia_audio_input_close_all, acacia_audio_input_get_device_id,
    acacia_audio_input_get_device_name, acacia_audio_input_get_diagnostics, acacia_audio_input_get_error,
    acacia_audio_input_get_format, acacia_audio_input_get_monitor_drift, acacia_audio_input_get_monitor_voice,
    acacia_audio_input_get_permission, acacia_audio_input_get_permission_error, acacia_audio_input_get_position,
    acacia_audio_input_is_capturing, acacia_audio_input_is_suspended, acacia_audio_input_monitor,
    acacia_audio_input_open, acacia_audio_input_read, acacia_audio_input_release,
    acacia_audio_input_request_permission, acacia_audio_input_stop, acacia_audio_input_stop_monitor,
};
pub use device::input_processing::{
    acacia_audio_input_get_processing_capabilities, acacia_audio_input_get_processing_status,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[cfg(feature = "dimension-2d")]
pub use device::listener::{
    acacia_audio_listener2d_get_index, acacia_audio_listener2d_get_volume, acacia_audio_listener2d_get_weight,
    acacia_audio_listener2d_get_zone_layers, acacia_audio_listener2d_set_index, acacia_audio_listener2d_set_volume,
    acacia_audio_listener2d_set_weight, acacia_audio_listener2d_set_zone_layers,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[cfg(feature = "dimension-3d")]
pub use device::listener::{
    acacia_audio_listener3d_get_index, acacia_audio_listener3d_get_volume, acacia_audio_listener3d_get_weight,
    acacia_audio_listener3d_get_zone_layers, acacia_audio_listener3d_set_index, acacia_audio_listener3d_set_volume,
    acacia_audio_listener3d_set_weight, acacia_audio_listener3d_set_zone_layers,
};
pub use device::listeners::{
    acacia_audio_get_listener, acacia_audio_get_listener_zone_filter, acacia_audio_get_listeners,
    acacia_audio_set_listener, acacia_audio_set_listener_zone_filter, acacia_audio_voice_get_listeners,
    acacia_audio_voice_set_listeners,
};
pub use device::memory::{
    acacia_audio_memory_create, acacia_audio_memory_from_runtime, acacia_audio_memory_release,
    acacia_audio_memory_usage, acacia_audio_sample_memory, acacia_audio_set_memory_limit,
};
pub use device::midi::bank::{
    acacia_audio_midi_articulation_validate, acacia_audio_midi_bank_create, acacia_audio_midi_bank_find,
    acacia_audio_midi_bank_from_dls, acacia_audio_midi_bank_info, acacia_audio_midi_bank_instrument,
    acacia_audio_midi_bank_instrument_name, acacia_audio_midi_bank_region, acacia_audio_midi_bank_sample,
};
pub use device::midi::decoder::{
    acacia_audio_midi_decoder_create, acacia_audio_midi_decoder_read, acacia_audio_midi_decoder_reset,
    acacia_audio_midi_decoder_status,
};
pub use device::midi::devices::{
    acacia_audio_midi_access_error, acacia_audio_midi_access_snapshot, acacia_audio_midi_device_close,
    acacia_audio_midi_device_release, acacia_audio_midi_device_text, acacia_audio_midi_input_next_bytes,
    acacia_audio_midi_input_open, acacia_audio_midi_input_read, acacia_audio_midi_input_status,
    acacia_audio_midi_output_cancel, acacia_audio_midi_output_clear, acacia_audio_midi_output_open,
    acacia_audio_midi_output_schedule, acacia_audio_midi_output_send, acacia_audio_midi_output_status,
    acacia_audio_midi_port_text, acacia_audio_midi_ports_snapshot, acacia_audio_midi_request_access,
};
pub use device::midi::file::{
    acacia_audio_midi_file_event, acacia_audio_midi_file_info, acacia_audio_midi_file_parse,
    acacia_audio_midi_file_playback_create, acacia_audio_midi_file_playback_loop,
    acacia_audio_midi_file_playback_pause, acacia_audio_midi_file_playback_peek, acacia_audio_midi_file_playback_read,
    acacia_audio_midi_file_playback_seek, acacia_audio_midi_file_playback_status, acacia_audio_midi_file_playback_stop,
    acacia_audio_midi_file_playback_timeline, acacia_audio_midi_file_timeline_create,
    acacia_audio_midi_file_timeline_event, acacia_audio_midi_file_timeline_info, acacia_audio_midi_file_track_info,
};
pub use device::midi::sampler::{
    acacia_audio_midi_monitor_read, acacia_audio_play_midi, acacia_audio_voice_clear_midi_messages,
    acacia_audio_voice_get_midi_sampler, acacia_audio_voice_midi_monitor_create, acacia_audio_voice_seek_midi,
    acacia_audio_voice_send_midi, acacia_audio_voice_set_midi_looping,
};
pub use device::midi::scheduler::{
    acacia_audio_midi_scheduler_cancel, acacia_audio_midi_scheduler_clear, acacia_audio_midi_scheduler_create,
    acacia_audio_midi_scheduler_read, acacia_audio_midi_scheduler_schedule, acacia_audio_midi_scheduler_status,
};
pub use device::midi::{acacia_audio_midi_message_validate, acacia_audio_midi_release};
pub use device::mixer::{
    acacia_audio_mixer_get_bus_muted, acacia_audio_mixer_get_bus_paused, acacia_audio_mixer_get_bus_soloed,
    acacia_audio_mixer_get_bus_volume, acacia_audio_mixer_get_latency_compensation, acacia_audio_mixer_set_bus_muted,
    acacia_audio_mixer_set_bus_paused, acacia_audio_mixer_set_bus_soloed, acacia_audio_mixer_set_bus_volume,
    acacia_audio_mixer_set_latency_compensation,
};
pub use device::modulation::acacia_audio_get_modulation_latency_frames;
pub use device::monitor::{
    acacia_audio_voice_monitor_acquire, acacia_audio_voice_monitor_poll_marker, acacia_audio_voice_monitor_read,
    acacia_audio_voice_monitor_release,
};
pub use device::offline::{
    acacia_audio_analysis_create, acacia_audio_analysis_get_envelope, acacia_audio_analysis_get_error,
    acacia_audio_analysis_get_loudness, acacia_audio_analysis_get_onset, acacia_audio_analysis_get_progress,
    acacia_audio_analysis_poll_onset, acacia_audio_analysis_read_constant_q,
    acacia_audio_analysis_read_loudness_histogram, acacia_audio_analysis_read_spectrum, acacia_audio_analysis_release,
    acacia_audio_analysis_step,
};
pub use device::onset::{
    acacia_audio_mixer_get_onset, acacia_audio_mixer_is_onset_running, acacia_audio_mixer_poll_onset,
    acacia_audio_mixer_reset_onset, acacia_audio_mixer_start_onset, acacia_audio_mixer_stop_onset,
};
pub use device::options::FfiAudioPlayOptions;
pub use device::oscillator::{
    acacia_audio_play_oscillator, acacia_audio_voice_get_oscillator, acacia_audio_voice_reset_oscillator_phase,
    acacia_audio_voice_set_oscillator,
};
pub use device::output::{
    acacia_audio_get_mix_format, acacia_audio_get_mix_layout, acacia_audio_get_output_device_id,
    acacia_audio_get_output_device_name, acacia_audio_get_output_error, acacia_audio_get_output_fallback_backend,
    acacia_audio_get_output_format, acacia_audio_get_output_mode, acacia_audio_get_session_error,
    acacia_audio_get_session_state, acacia_audio_output_device_selection_supported, acacia_audio_output_mode_pending,
    acacia_audio_render, acacia_audio_resume_session, acacia_audio_set_output_fallback_backend,
    acacia_audio_set_output_mode, acacia_audio_switch_output_device,
};
pub use device::pcm::{
    acacia_audio_input_subscribe_pcm, acacia_audio_mixer_subscribe_pcm, acacia_audio_pcm_get_format,
    acacia_audio_pcm_get_status, acacia_audio_pcm_read, acacia_audio_pcm_release, acacia_audio_pcm_stop,
    acacia_audio_voice_subscribe_pcm,
};
pub use device::pcm_stream::{
    acacia_audio_pcm_stream_finish, acacia_audio_pcm_stream_flush, acacia_audio_pcm_stream_get_status,
    acacia_audio_pcm_stream_open, acacia_audio_pcm_stream_release, acacia_audio_pcm_stream_try_resize_buffer,
    acacia_audio_pcm_stream_write,
};
pub use device::placement::acacia_audio_voice_set_placement;
pub use device::playback::{acacia_audio_play, acacia_audio_play_soundfield, acacia_audio_rotate_soundfield};
pub use device::preset::{
    acacia_audio_bus_apply_preset, acacia_audio_bus_get_preset_error, acacia_audio_bus_get_preset_load_state,
    acacia_audio_voice_apply_preset, acacia_audio_voice_get_preset_error, acacia_audio_voice_get_preset_load_state,
};
pub use device::processors::{
    acacia_audio_bus_add_processor, acacia_audio_plugin_get_at, acacia_audio_plugin_get_count,
    acacia_audio_plugin_get_name, acacia_audio_plugin_get_path, acacia_audio_plugin_get_processor_at,
    acacia_audio_plugin_get_processor_count, acacia_audio_plugin_load, acacia_audio_plugin_unload,
    acacia_audio_processor_find, acacia_audio_processor_get_at, acacia_audio_processor_get_count,
    acacia_audio_processor_get_info, acacia_audio_processor_get_name, acacia_audio_processor_get_param_data_default,
    acacia_audio_processor_get_param_info, acacia_audio_processor_get_param_name,
    acacia_audio_processor_register_effect, acacia_audio_processor_register_spatializer,
    acacia_audio_processor_unregister, acacia_audio_voice_add_processor,
};
pub use device::recording::{
    acacia_audio_input_start_recording, acacia_audio_mixer_start_recording, acacia_audio_recording_finish,
    acacia_audio_recording_get_format, acacia_audio_recording_get_status, acacia_audio_recording_release,
    acacia_audio_recording_set_paused, acacia_audio_recording_stop, acacia_audio_voice_start_recording,
};
pub use device::rooms::{
    acacia_audio_portal_get_back_room, acacia_audio_portal_get_front_room, acacia_audio_portal_get_name,
    acacia_audio_portal_get_openness, acacia_audio_portal_set_back_room, acacia_audio_portal_set_front_room,
    acacia_audio_portal_set_name, acacia_audio_portal_set_openness, acacia_audio_portal_validate,
    acacia_audio_room_get_name, acacia_audio_room_get_room_tone, acacia_audio_room_get_room_tone_volume,
    acacia_audio_room_get_wall_material, acacia_audio_room_set_name, acacia_audio_room_set_room_tone,
    acacia_audio_room_set_room_tone_volume, acacia_audio_room_set_wall_material, acacia_audio_room_validate,
};
pub use device::routing::{
    acacia_audio_bus_clear_sidechain, acacia_audio_bus_get_send, acacia_audio_bus_remove_send,
    acacia_audio_bus_set_send, acacia_audio_bus_set_sidechain, acacia_audio_voice_get_reverb_level,
    acacia_audio_voice_get_send, acacia_audio_voice_set_reverb_level,
};
pub use device::schedule::{
    acacia_audio_clock_schedule_beat, acacia_audio_clock_schedule_quantized, acacia_audio_schedule_read,
    acacia_audio_schedule_release,
};
pub use device::source_graph::{
    acacia_audio_source_graph_create, acacia_audio_source_graph_read, acacia_audio_source_graph_validate,
};
pub use device::source_graph_composition::{acacia_audio_source_graph_compose, acacia_audio_source_graph_preset};
pub use device::source_graph_playback::{
    acacia_audio_graph_replace, acacia_audio_graph_replacement_state, acacia_audio_graph_set_boolean,
    acacia_audio_graph_set_float, acacia_audio_graph_set_integer, acacia_audio_graph_trigger,
    acacia_audio_play_source_graph, acacia_audio_source_graph_prepare, acacia_audio_source_graph_release,
};
pub use device::spatial::{
    acacia_audio_voice_get_listener_occlusion, acacia_audio_voice_set_cone, acacia_audio_voice_set_listener_occlusion,
    acacia_audio_voice_set_occlusion,
};
pub use device::status::{
    acacia_audio_get_diagnostics, acacia_audio_get_web_autoplay_resumed, acacia_audio_reset_costs,
};
pub use device::stream_buffers::{
    acacia_audio_get_stream_buffer_status, acacia_audio_get_stream_buffers, acacia_audio_set_stream_buffers,
    acacia_audio_stream_prefetch_create, acacia_audio_stream_prefetch_get_frames, acacia_audio_stream_prefetch_release,
};
pub use device::time_stretch::{
    acacia_audio_voice_get_time_stretch, acacia_audio_voice_get_time_stretch_lookahead, acacia_audio_voice_set_tempo,
    acacia_audio_voice_set_time_stretch, acacia_audio_voice_set_transpose_semitones,
};
pub use device::transport::{
    acacia_audio_voice_get_loop_region, acacia_audio_voice_get_looping, acacia_audio_voice_seek,
    acacia_audio_voice_set_loop_region, acacia_audio_voice_set_looping, acacia_audio_voice_stop_at,
};
pub use device::voice::{
    acacia_audio_voice_get_pan, acacia_audio_voice_get_playback_rate, acacia_audio_voice_get_position,
    acacia_audio_voice_get_state, acacia_audio_voice_get_tape_speed, acacia_audio_voice_get_volume,
    acacia_audio_voice_is_finished, acacia_audio_voice_key_off, acacia_audio_voice_pause, acacia_audio_voice_resume,
    acacia_audio_voice_set_pan, acacia_audio_voice_set_playback_rate, acacia_audio_voice_set_tape_speed,
    acacia_audio_voice_set_volume, acacia_audio_voice_stop,
};
pub use device::voice_mix::{
    acacia_audio_voice_get_mix_matrix_gains, acacia_audio_voice_get_mix_matrix_info, acacia_audio_voice_set_mix_matrix,
};
pub use events::FFI_ERROR_BOOL;
pub use events::clock::acacia_audio_clock_get_dropped_notices;
pub use events::event::{
    acacia_audio_concurrency_configure, acacia_audio_concurrency_get, acacia_audio_concurrency_remove,
    acacia_audio_event_cancel_transition, acacia_audio_event_create, acacia_audio_event_get_asset_reference,
    acacia_audio_event_get_bus, acacia_audio_event_get_child, acacia_audio_event_get_concurrency_owner,
    acacia_audio_event_get_effect_bypass, acacia_audio_event_get_effect_count, acacia_audio_event_get_effect_kind,
    acacia_audio_event_get_effect_param, acacia_audio_event_get_effect_param_bool,
    acacia_audio_event_get_effect_param_count, acacia_audio_event_get_effect_param_data,
    acacia_audio_event_get_effect_param_info, acacia_audio_event_get_effect_param_int,
    acacia_audio_event_get_effect_param_name, acacia_audio_event_get_effective_listeners, acacia_audio_event_get_error,
    acacia_audio_event_get_inherit_bus, acacia_audio_event_get_inherit_parameters, acacia_audio_event_get_listeners,
    acacia_audio_event_get_modulator, acacia_audio_event_get_parameter, acacia_audio_event_get_parent,
    acacia_audio_event_get_paused, acacia_audio_event_get_playback_rate, acacia_audio_event_get_send,
    acacia_audio_event_get_snapshot_intensity, acacia_audio_event_get_state, acacia_audio_event_get_time_stretch,
    acacia_audio_event_get_timeline_position, acacia_audio_event_get_transition_status, acacia_audio_event_get_volume,
    acacia_audio_event_is_released, acacia_audio_event_is_runtime_owned, acacia_audio_event_key_off,
    acacia_audio_event_pause, acacia_audio_event_release, acacia_audio_event_resume,
    acacia_audio_event_set_concurrency_owner, acacia_audio_event_set_effect_bypass,
    acacia_audio_event_set_effect_param, acacia_audio_event_set_effect_param_bool,
    acacia_audio_event_set_effect_param_data, acacia_audio_event_set_effect_param_int,
    acacia_audio_event_set_inherit_bus, acacia_audio_event_set_inherit_parameters, acacia_audio_event_set_listeners,
    acacia_audio_event_set_parameter, acacia_audio_event_set_parameter_label, acacia_audio_event_set_placement,
    acacia_audio_event_set_playback_rate, acacia_audio_event_set_programmer_clip,
    acacia_audio_event_set_snapshot_intensity, acacia_audio_event_set_tempo, acacia_audio_event_set_time_stretch,
    acacia_audio_event_set_timeline_position, acacia_audio_event_set_transpose_semitones,
    acacia_audio_event_set_volume, acacia_audio_event_start, acacia_audio_event_stop,
    acacia_audio_event_trigger_transition, acacia_audio_get_global_parameter, acacia_audio_set_global_parameter,
};
pub use events::inspection::{
    acacia_audio_inspection_capture, acacia_audio_inspection_command, acacia_audio_inspection_read,
    acacia_audio_inspection_release,
};
pub use events::modulator_control::{
    acacia_audio_bus_get_modulator, acacia_audio_bus_set_modulator, acacia_audio_modulator_get,
    acacia_audio_modulator_release, acacia_audio_modulator_restart, acacia_audio_voice_get_modulator,
};
pub use events::notices::acacia_audio_event_get_marker_name;
pub use events::snapshots::{
    acacia_audio_snapshot_activate, acacia_audio_snapshot_deactivate, acacia_audio_snapshot_get_fade_in,
    acacia_audio_snapshot_get_fade_out, acacia_audio_snapshot_get_name, acacia_audio_snapshot_is_active,
    acacia_audio_snapshot_register,
};
#[cfg(feature = "dimension-2d")]
pub use events::source::{
    acacia_audio_source2d_add, acacia_audio_source2d_clear_sound, acacia_audio_source2d_get,
    acacia_audio_source2d_get_attenuation_curve, acacia_audio_source2d_has_sound, acacia_audio_source2d_pause_all,
    acacia_audio_source2d_play, acacia_audio_source2d_resume_all, acacia_audio_source2d_set,
    acacia_audio_source2d_set_attenuation, acacia_audio_source2d_set_sound, acacia_audio_source2d_stop_all,
};
#[cfg(feature = "dimension-3d")]
pub use events::source::{
    acacia_audio_source3d_add, acacia_audio_source3d_clear_sound, acacia_audio_source3d_get,
    acacia_audio_source3d_get_attenuation_curve, acacia_audio_source3d_has_sound, acacia_audio_source3d_pause_all,
    acacia_audio_source3d_play, acacia_audio_source3d_resume_all, acacia_audio_source3d_set,
    acacia_audio_source3d_set_attenuation, acacia_audio_source3d_set_sound, acacia_audio_source3d_stop_all,
};
#[cfg(feature = "test-fixtures")]
pub mod error_test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use error_test_fixtures::acacia_test_audio_error;
#[cfg(feature = "test-fixtures")]
pub mod tween_test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use tween_test_fixtures::acacia_test_tween_audio_voice;

pub use value::{acacia_audio_last_error, acacia_audio_last_error_numbers, acacia_audio_last_error_text};

mod exports;
pub use exports::{DOMAIN_FFI_EXPORTS, retain_domain_ffi_exports};

pub(crate) fn read_audio<T>(
    f: impl FnOnce(&acacia_audio_device::AudioState) -> T,
) -> Result<T, acacia_scripting_core::StatusCode> {
    acacia_scripting_core::ffi::access::read_resource::<acacia_audio_device::Audio, _>(|audio| {
        f(acacia_audio_device::AudioState::of(audio))
    })
}

pub(crate) fn read_audio_optional<T>(f: impl FnOnce(&acacia_audio_device::AudioState) -> T) -> Option<Option<T>> {
    acacia_scripting_core::ffi::access::read_resource_optional::<acacia_audio_device::Audio, _>(|audio| {
        f(acacia_audio_device::AudioState::of(audio))
    })
}

pub(crate) fn write_audio<T>(
    f: impl FnOnce(&mut acacia_audio_device::AudioState) -> T,
) -> Result<T, acacia_scripting_core::StatusCode> {
    acacia_scripting_core::ffi::access::write_resource::<acacia_audio_device::Audio, _>(|audio| {
        f(acacia_audio_device::AudioState::of_mut(audio))
    })
}

pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_audio_core::clip::AudioClip as acacia_core::Asset>::TYPE_NAME,
        <acacia_audio_event_model::AudioEvent as acacia_core::Asset>::TYPE_NAME,
        <acacia_audio_mixer::event::snapshot::AudioSnapshot as acacia_core::Asset>::TYPE_NAME,
        <acacia_audio_spatial::schema::AudioSurfaceMaterial as acacia_core::Asset>::TYPE_NAME,
        <acacia_audio_device::source_graph::AudioSourceGraphDefinition as acacia_core::Asset>::TYPE_NAME,
        <acacia_audio_event_model::schema::AudioLanguageVariants as acacia_core::Asset>::TYPE_NAME,
        "acacia.audio.audiomixersettings",
    ]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    loaded_asset::register();
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;
