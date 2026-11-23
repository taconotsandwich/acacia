pub use acacia_audio_device::ffi::ambisonics::acacia_audio_ambisonic_conversion_matrix;
pub use acacia_audio_device::ffi::ambisonics::acacia_audio_ambisonic_decoding_matrix;
pub use acacia_audio_device::ffi::ambisonics::acacia_audio_ambisonic_encoding_matrix;
pub use acacia_audio_device::ffi::ambisonics::acacia_audio_ambisonic_rotation_matrix;
pub use acacia_audio_device::ffi::ambisonics::acacia_audio_voice_get_ambisonic_options;
pub use acacia_audio_device::ffi::ambisonics::acacia_audio_voice_set_ambisonic_rotation;
pub use acacia_audio_device::ffi::automation::acacia_audio_automation_add_point;
pub use acacia_audio_device::ffi::automation::acacia_audio_automation_cancel;
pub use acacia_audio_device::ffi::automation::acacia_audio_automation_get_points;
pub use acacia_audio_device::ffi::automation::acacia_audio_automation_remove_points;
pub use acacia_audio_device::ffi::automation::acacia_audio_automation_replace;
pub use acacia_audio_device::ffi::automation::acacia_audio_automation_schedule;
pub use acacia_audio_device::ffi::clip::{acacia_audio_clip_buffered, acacia_audio_clip_generated};
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_get_ambisonic_format;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_get_cue;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_get_cue_count;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_get_cue_text;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_get_loop;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_get_loop_count;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_get_speaker_layout;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_with_ambisonic_format;
pub use acacia_audio_device::ffi::clip_metadata::acacia_audio_clip_with_speaker_layout;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_bar;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_beat;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_bpm;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_output_latency_frames;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_output_latency_seconds;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_signature;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_subdivisions;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_get_ticks_per_quarter_note;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_quantize;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_set_bpm;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_set_signature;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_set_ticks_per_quarter_note;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_subscribe_subdivision;
pub use acacia_audio_device::ffi::clock::acacia_audio_clock_unsubscribe_subdivision;
pub use acacia_audio_device::ffi::effects::acacia_audio_bus_add_effect;
pub use acacia_audio_device::ffi::effects::acacia_audio_bus_get_effect;
pub use acacia_audio_device::ffi::effects::acacia_audio_bus_get_effect_count;
pub use acacia_audio_device::ffi::effects::acacia_audio_bus_get_effect_latency_frames;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_bypass;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_cost;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_error;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_latency_frames;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_load_state;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_param;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_param_bool;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_param_count;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_param_data;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_param_info;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_param_int;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_param_name;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_position;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_sidechain;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_get_type;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_move;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_remove;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_reset_cost;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_set_bypass;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_set_impulse_response;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_set_param;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_set_param_bool;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_set_param_data;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_set_param_int;
pub use acacia_audio_device::ffi::effects::acacia_audio_effect_set_sidechain;
pub use acacia_audio_device::ffi::effects::acacia_audio_voice_add_effect;
pub use acacia_audio_device::ffi::effects::acacia_audio_voice_get_effect;
pub use acacia_audio_device::ffi::effects::acacia_audio_voice_get_effect_count;
pub use acacia_audio_device::ffi::effects::acacia_audio_voice_get_effect_latency_frames;
pub use acacia_audio_event::ffi::clock::acacia_audio_clock_get_dropped_notices;
pub use acacia_scripting_core::FfiAudioQuantization;

pub use acacia_audio_core::ffi::channels::{
    acacia_audio_layout_from_wave_mask, acacia_audio_layout_get_wave_mask,
    acacia_audio_layout_validate, acacia_audio_mix_matrix_default, acacia_audio_mix_matrix_process,
};
pub use acacia_audio_device::ffi::file_recording::acacia_audio_file_recording_finish;
pub use acacia_audio_device::ffi::file_recording::acacia_audio_file_recording_get_error;
pub use acacia_audio_device::ffi::file_recording::acacia_audio_file_recording_get_format;
pub use acacia_audio_device::ffi::file_recording::acacia_audio_file_recording_get_status;
pub use acacia_audio_device::ffi::file_recording::acacia_audio_file_recording_release;
pub use acacia_audio_device::ffi::file_recording::acacia_audio_file_recording_stop;
pub use acacia_audio_device::ffi::file_recording::acacia_audio_input_start_file_recording;
pub use acacia_audio_device::ffi::geometry::acacia_audio_voice_get_geometry_occlusion;
pub use acacia_audio_device::ffi::geometry::acacia_audio_voice_set_geometry_occlusion;
pub use acacia_audio_device::ffi::global::{
    acacia_audio_get_dsp_time, acacia_audio_get_master_volume, acacia_audio_get_paused,
    acacia_audio_get_speed_of_sound, acacia_audio_set_default_spatializer,
    acacia_audio_set_master_volume, acacia_audio_set_paused, acacia_audio_set_speed_of_sound,
};
pub use acacia_audio_device::ffi::granular::acacia_audio_play_granular;
pub use acacia_audio_device::ffi::granular::acacia_audio_play_granular_at;
pub use acacia_audio_device::ffi::granular::acacia_audio_play_granular_attached;
pub use acacia_audio_device::ffi::granular::acacia_audio_voice_get_granular;
pub use acacia_audio_device::ffi::granular::acacia_audio_voice_get_granular_status;
pub use acacia_audio_device::ffi::granular::acacia_audio_voice_seek_granular;
pub use acacia_audio_device::ffi::granular::acacia_audio_voice_set_granular;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[cfg(feature = "dimension-2d")]
pub use acacia_audio_device::ffi::listener::{
    acacia_audio_listener2d_get_index, acacia_audio_listener2d_get_volume,
    acacia_audio_listener2d_get_weight, acacia_audio_listener2d_set_index,
    acacia_audio_listener2d_set_volume, acacia_audio_listener2d_set_weight,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[cfg(feature = "dimension-3d")]
pub use acacia_audio_device::ffi::listener::{
    acacia_audio_listener3d_get_index, acacia_audio_listener3d_get_volume,
    acacia_audio_listener3d_get_weight, acacia_audio_listener3d_set_index,
    acacia_audio_listener3d_set_volume, acacia_audio_listener3d_set_weight,
};
pub use acacia_audio_device::ffi::listeners::{
    acacia_audio_get_listener, acacia_audio_get_listeners, acacia_audio_set_listener,
    acacia_audio_voice_get_listeners, acacia_audio_voice_set_listeners,
};
pub use acacia_audio_device::ffi::mixer::{
    acacia_audio_mixer_get_bus_muted, acacia_audio_mixer_get_bus_paused,
    acacia_audio_mixer_get_bus_soloed, acacia_audio_mixer_get_bus_volume,
    acacia_audio_mixer_get_latency_compensation, acacia_audio_mixer_set_bus_muted,
    acacia_audio_mixer_set_bus_paused, acacia_audio_mixer_set_bus_soloed,
    acacia_audio_mixer_set_bus_volume, acacia_audio_mixer_set_latency_compensation,
};
pub use acacia_audio_device::ffi::modulation::acacia_audio_get_modulation_latency_frames;
pub use acacia_audio_device::ffi::monitor::acacia_audio_voice_monitor_acquire;
pub use acacia_audio_device::ffi::monitor::acacia_audio_voice_monitor_poll_marker;
pub use acacia_audio_device::ffi::monitor::acacia_audio_voice_monitor_read;
pub use acacia_audio_device::ffi::monitor::acacia_audio_voice_monitor_release;
pub use acacia_audio_device::ffi::options::FfiAudioPlayOptions;
pub use acacia_audio_device::ffi::oscillator::acacia_audio_play_oscillator;
pub use acacia_audio_device::ffi::oscillator::acacia_audio_play_oscillator_at;
pub use acacia_audio_device::ffi::oscillator::acacia_audio_play_oscillator_attached;
pub use acacia_audio_device::ffi::oscillator::acacia_audio_voice_get_oscillator;
pub use acacia_audio_device::ffi::oscillator::acacia_audio_voice_reset_oscillator_phase;
pub use acacia_audio_device::ffi::oscillator::acacia_audio_voice_set_oscillator;
pub use acacia_audio_device::ffi::pcm::acacia_audio_input_subscribe_pcm;
pub use acacia_audio_device::ffi::pcm::acacia_audio_mixer_subscribe_pcm;
pub use acacia_audio_device::ffi::pcm::acacia_audio_pcm_get_format;
pub use acacia_audio_device::ffi::pcm::acacia_audio_pcm_get_status;
pub use acacia_audio_device::ffi::pcm::acacia_audio_pcm_read;
pub use acacia_audio_device::ffi::pcm::acacia_audio_pcm_release;
pub use acacia_audio_device::ffi::pcm::acacia_audio_pcm_stop;
pub use acacia_audio_device::ffi::pcm::acacia_audio_voice_subscribe_pcm;
pub use acacia_audio_device::ffi::pcm_stream::acacia_audio_pcm_stream_finish;
pub use acacia_audio_device::ffi::pcm_stream::acacia_audio_pcm_stream_flush;
pub use acacia_audio_device::ffi::pcm_stream::acacia_audio_pcm_stream_get_status;
pub use acacia_audio_device::ffi::pcm_stream::acacia_audio_pcm_stream_open;
pub use acacia_audio_device::ffi::pcm_stream::acacia_audio_pcm_stream_release;
pub use acacia_audio_device::ffi::pcm_stream::acacia_audio_pcm_stream_try_resize_buffer;
pub use acacia_audio_device::ffi::pcm_stream::acacia_audio_pcm_stream_write;
pub use acacia_audio_device::ffi::placement::acacia_audio_voice_attach;
#[cfg(feature = "dimension-2d")]
pub use acacia_audio_device::ffi::placement::acacia_audio_voice_set_position2d;
#[cfg(feature = "dimension-3d")]
pub use acacia_audio_device::ffi::placement::acacia_audio_voice_set_position3d;
pub use acacia_audio_device::ffi::playback::acacia_audio_play;
#[cfg(feature = "dimension-3d")]
pub use acacia_audio_device::ffi::playback::acacia_audio_play_at;
#[cfg(feature = "dimension-2d")]
pub use acacia_audio_device::ffi::playback::acacia_audio_play_at_2d;
pub use acacia_audio_device::ffi::preset::{
    acacia_audio_bus_apply_preset, acacia_audio_bus_get_preset_error,
    acacia_audio_bus_get_preset_load_state, acacia_audio_voice_apply_preset,
    acacia_audio_voice_get_preset_error, acacia_audio_voice_get_preset_load_state,
};
pub use acacia_audio_device::ffi::recording::acacia_audio_input_start_recording;
pub use acacia_audio_device::ffi::recording::acacia_audio_mixer_start_recording;
pub use acacia_audio_device::ffi::recording::acacia_audio_recording_finish;
pub use acacia_audio_device::ffi::recording::acacia_audio_recording_get_format;
pub use acacia_audio_device::ffi::recording::acacia_audio_recording_get_status;
pub use acacia_audio_device::ffi::recording::acacia_audio_recording_release;
pub use acacia_audio_device::ffi::recording::acacia_audio_recording_set_paused;
pub use acacia_audio_device::ffi::recording::acacia_audio_recording_stop;
pub use acacia_audio_device::ffi::recording::acacia_audio_voice_start_recording;
pub use acacia_audio_device::ffi::reverb_zones::acacia_audio_reverb_zone_create;
pub use acacia_audio_device::ffi::reverb_zones::acacia_audio_reverb_zone_get;
pub use acacia_audio_device::ffi::reverb_zones::acacia_audio_reverb_zone_list;
pub use acacia_audio_device::ffi::reverb_zones::acacia_audio_reverb_zone_remove;
pub use acacia_audio_device::ffi::reverb_zones::acacia_audio_reverb_zone_set;
pub use acacia_audio_device::ffi::reverb_zones::acacia_audio_voice_get_reverb_level;
pub use acacia_audio_device::ffi::reverb_zones::acacia_audio_voice_set_reverb_level;
pub use acacia_audio_device::ffi::routing::acacia_audio_bus_clear_sidechain;
pub use acacia_audio_device::ffi::routing::acacia_audio_bus_get_send;
pub use acacia_audio_device::ffi::routing::acacia_audio_bus_remove_send;
pub use acacia_audio_device::ffi::routing::acacia_audio_bus_set_send;
pub use acacia_audio_device::ffi::routing::acacia_audio_bus_set_sidechain;
pub use acacia_audio_device::ffi::routing::acacia_audio_voice_get_send;
pub use acacia_audio_device::ffi::routing::acacia_audio_voice_remove_send;
pub use acacia_audio_device::ffi::routing::acacia_audio_voice_set_send;
pub use acacia_audio_device::ffi::schedule::acacia_audio_clock_schedule_beat;
pub use acacia_audio_device::ffi::schedule::acacia_audio_clock_schedule_quantized;
pub use acacia_audio_device::ffi::schedule::acacia_audio_schedule_read;
pub use acacia_audio_device::ffi::schedule::acacia_audio_schedule_release;
pub use acacia_audio_device::ffi::source_graph::acacia_audio_source_graph_create;
pub use acacia_audio_device::ffi::source_graph::acacia_audio_source_graph_read;
pub use acacia_audio_device::ffi::source_graph::acacia_audio_source_graph_validate;
pub use acacia_audio_device::ffi::source_graph_composition::acacia_audio_source_graph_compose;
pub use acacia_audio_device::ffi::source_graph_composition::acacia_audio_source_graph_preset;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_graph_replace;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_graph_replacement_state;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_graph_set_boolean;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_graph_set_float;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_graph_set_integer;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_graph_trigger;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_play_source_graph;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_play_source_graph_at;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_play_source_graph_attached;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_source_graph_prepare;
pub use acacia_audio_device::ffi::source_graph_playback::acacia_audio_source_graph_release;
pub use acacia_audio_device::ffi::spatial::{
    acacia_audio_voice_get_listener_occlusion, acacia_audio_voice_set_cone,
    acacia_audio_voice_set_listener_occlusion, acacia_audio_voice_set_occlusion,
};
pub use acacia_audio_device::ffi::status::acacia_audio_get_diagnostics;
pub use acacia_audio_device::ffi::status::acacia_audio_get_web_autoplay_resumed;
pub use acacia_audio_device::ffi::status::acacia_audio_reset_costs;
pub use acacia_audio_device::ffi::stream_buffers::acacia_audio_get_stream_buffer_status;
pub use acacia_audio_device::ffi::stream_buffers::acacia_audio_get_stream_buffers;
pub use acacia_audio_device::ffi::stream_buffers::acacia_audio_set_stream_buffers;
pub use acacia_audio_device::ffi::time_stretch::acacia_audio_voice_get_time_stretch;
pub use acacia_audio_device::ffi::time_stretch::acacia_audio_voice_get_time_stretch_lookahead;
pub use acacia_audio_device::ffi::time_stretch::acacia_audio_voice_set_tempo;
pub use acacia_audio_device::ffi::time_stretch::acacia_audio_voice_set_time_stretch;
pub use acacia_audio_device::ffi::time_stretch::acacia_audio_voice_set_transpose_semitones;
pub use acacia_audio_device::ffi::transport::acacia_audio_voice_get_loop_region;
pub use acacia_audio_device::ffi::transport::acacia_audio_voice_get_looping;
pub use acacia_audio_device::ffi::transport::acacia_audio_voice_seek;
pub use acacia_audio_device::ffi::transport::acacia_audio_voice_set_loop_region;
pub use acacia_audio_device::ffi::transport::acacia_audio_voice_set_looping;
pub use acacia_audio_device::ffi::transport::acacia_audio_voice_stop_at;
pub use acacia_audio_device::ffi::voice::{
    acacia_audio_voice_get_pan, acacia_audio_voice_get_playback_rate,
    acacia_audio_voice_get_position, acacia_audio_voice_get_state,
    acacia_audio_voice_get_tape_speed, acacia_audio_voice_get_volume,
    acacia_audio_voice_is_finished, acacia_audio_voice_key_off, acacia_audio_voice_pause,
    acacia_audio_voice_resume, acacia_audio_voice_set_pan, acacia_audio_voice_set_playback_rate,
    acacia_audio_voice_set_tape_speed, acacia_audio_voice_set_volume, acacia_audio_voice_stop,
};
pub use acacia_audio_device::ffi::voice_mix::acacia_audio_voice_get_mix_matrix_gains;
pub use acacia_audio_device::ffi::voice_mix::acacia_audio_voice_get_mix_matrix_info;
pub use acacia_audio_device::ffi::voice_mix::acacia_audio_voice_set_mix_matrix;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_bus_get_modulator;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_bus_set_modulator;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_modulator_get;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_modulator_release;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_modulator_remove;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_modulator_restart;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_voice_get_modulator;
pub use acacia_audio_event::ffi::modulator_control::acacia_audio_voice_set_modulator;
#[cfg(feature = "dimension-2d")]
pub use acacia_audio_event::ffi::source::{
    acacia_audio_source2d_add, acacia_audio_source2d_clear_sound, acacia_audio_source2d_get,
    acacia_audio_source2d_has_sound, acacia_audio_source2d_pause_all, acacia_audio_source2d_play,
    acacia_audio_source2d_resume_all, acacia_audio_source2d_set, acacia_audio_source2d_set_sound,
    acacia_audio_source2d_stop_all,
};
#[cfg(feature = "dimension-2d")]
pub use acacia_audio_event::ffi::source::{
    acacia_audio_source2d_get_attenuation_curve, acacia_audio_source2d_set_attenuation,
};
#[cfg(feature = "dimension-3d")]
pub use acacia_audio_event::ffi::source::{
    acacia_audio_source3d_add, acacia_audio_source3d_clear_sound, acacia_audio_source3d_get,
    acacia_audio_source3d_has_sound, acacia_audio_source3d_pause_all, acacia_audio_source3d_play,
    acacia_audio_source3d_resume_all, acacia_audio_source3d_set, acacia_audio_source3d_set_sound,
    acacia_audio_source3d_stop_all,
};
#[cfg(feature = "dimension-3d")]
pub use acacia_audio_event::ffi::source::{
    acacia_audio_source3d_get_attenuation_curve, acacia_audio_source3d_set_attenuation,
};
