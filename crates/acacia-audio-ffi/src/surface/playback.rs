pub use crate::device::ambisonics::acacia_audio_ambisonic_conversion_matrix;
pub use crate::device::ambisonics::acacia_audio_ambisonic_decoding_matrix;
pub use crate::device::ambisonics::acacia_audio_ambisonic_encoding_matrix;
pub use crate::device::ambisonics::acacia_audio_ambisonic_rotation_matrix;
pub use crate::device::ambisonics::acacia_audio_voice_get_ambisonic_options;
pub use crate::device::ambisonics::acacia_audio_voice_set_ambisonic_rotation;
pub use crate::device::automation::acacia_audio_automation_add_point;
pub use crate::device::automation::acacia_audio_automation_cancel;
pub use crate::device::automation::acacia_audio_automation_get_points;
pub use crate::device::automation::acacia_audio_automation_remove_points;
pub use crate::device::automation::acacia_audio_automation_replace;
pub use crate::device::automation::acacia_audio_automation_schedule;
pub use crate::device::clip::{acacia_audio_clip_buffered, acacia_audio_clip_generated};
pub use crate::device::clip_metadata::acacia_audio_clip_get_ambisonic_format;
pub use crate::device::clip_metadata::acacia_audio_clip_get_cue;
pub use crate::device::clip_metadata::acacia_audio_clip_get_cue_count;
pub use crate::device::clip_metadata::acacia_audio_clip_get_cue_text;
pub use crate::device::clip_metadata::acacia_audio_clip_get_loop;
pub use crate::device::clip_metadata::acacia_audio_clip_get_loop_count;
pub use crate::device::clip_metadata::acacia_audio_clip_get_speaker_layout;
pub use crate::device::clip_metadata::acacia_audio_clip_with_ambisonic_format;
pub use crate::device::clip_metadata::acacia_audio_clip_with_speaker_layout;
pub use crate::device::clock::acacia_audio_clock_get_bar;
pub use crate::device::clock::acacia_audio_clock_get_beat;
pub use crate::device::clock::acacia_audio_clock_get_bpm;
pub use crate::device::clock::acacia_audio_clock_get_output_latency_frames;
pub use crate::device::clock::acacia_audio_clock_get_output_latency_seconds;
pub use crate::device::clock::acacia_audio_clock_get_signature;
pub use crate::device::clock::acacia_audio_clock_get_subdivisions;
pub use crate::device::clock::acacia_audio_clock_get_ticks_per_quarter_note;
pub use crate::device::clock::acacia_audio_clock_quantize;
pub use crate::device::clock::acacia_audio_clock_set_bpm;
pub use crate::device::clock::acacia_audio_clock_set_signature;
pub use crate::device::clock::acacia_audio_clock_set_ticks_per_quarter_note;
pub use crate::device::clock::acacia_audio_clock_subscribe_subdivision;
pub use crate::device::clock::acacia_audio_clock_unsubscribe_subdivision;
pub use crate::device::effects::acacia_audio_bus_add_effect;
pub use crate::device::effects::acacia_audio_bus_get_effect;
pub use crate::device::effects::acacia_audio_bus_get_effect_count;
pub use crate::device::effects::acacia_audio_bus_get_effect_latency_frames;
pub use crate::device::effects::acacia_audio_effect_get_bypass;
pub use crate::device::effects::acacia_audio_effect_get_cost;
pub use crate::device::effects::acacia_audio_effect_get_error;
pub use crate::device::effects::acacia_audio_effect_get_latency_frames;
pub use crate::device::effects::acacia_audio_effect_get_load_state;
pub use crate::device::effects::acacia_audio_effect_get_param;
pub use crate::device::effects::acacia_audio_effect_get_param_bool;
pub use crate::device::effects::acacia_audio_effect_get_param_count;
pub use crate::device::effects::acacia_audio_effect_get_param_data;
pub use crate::device::effects::acacia_audio_effect_get_param_info;
pub use crate::device::effects::acacia_audio_effect_get_param_int;
pub use crate::device::effects::acacia_audio_effect_get_param_name;
pub use crate::device::effects::acacia_audio_effect_get_position;
pub use crate::device::effects::acacia_audio_effect_get_sidechain;
pub use crate::device::effects::acacia_audio_effect_get_type;
pub use crate::device::effects::acacia_audio_effect_move;
pub use crate::device::effects::acacia_audio_effect_remove;
pub use crate::device::effects::acacia_audio_effect_reset_cost;
pub use crate::device::effects::acacia_audio_effect_set_bypass;
pub use crate::device::effects::acacia_audio_effect_set_impulse_response;
pub use crate::device::effects::acacia_audio_effect_set_param;
pub use crate::device::effects::acacia_audio_effect_set_param_bool;
pub use crate::device::effects::acacia_audio_effect_set_param_data;
pub use crate::device::effects::acacia_audio_effect_set_param_int;
pub use crate::device::effects::acacia_audio_effect_set_sidechain;
pub use crate::device::effects::acacia_audio_voice_add_effect;
pub use crate::device::effects::acacia_audio_voice_get_effect;
pub use crate::device::effects::acacia_audio_voice_get_effect_count;
pub use crate::device::effects::acacia_audio_voice_get_effect_latency_frames;
pub use crate::events::clock::acacia_audio_clock_get_dropped_notices;
pub use acacia_scripting_core::FfiAudioQuantization;

pub use crate::device::file_recording::acacia_audio_file_recording_finish;
pub use crate::device::file_recording::acacia_audio_file_recording_get_error;
pub use crate::device::file_recording::acacia_audio_file_recording_get_format;
pub use crate::device::file_recording::acacia_audio_file_recording_get_status;
pub use crate::device::file_recording::acacia_audio_file_recording_release;
pub use crate::device::file_recording::acacia_audio_file_recording_stop;
pub use crate::device::file_recording::acacia_audio_input_start_file_recording;
pub use crate::device::geometry::acacia_audio_voice_get_geometry_occlusion;
pub use crate::device::geometry::acacia_audio_voice_set_geometry_occlusion;
pub use crate::device::global::{
    acacia_audio_get_dsp_time, acacia_audio_get_master_volume, acacia_audio_get_paused,
    acacia_audio_get_speed_of_sound, acacia_audio_set_default_spatializer,
    acacia_audio_set_master_volume, acacia_audio_set_paused, acacia_audio_set_speed_of_sound,
};
pub use crate::device::granular::acacia_audio_play_granular;
pub use crate::device::granular::acacia_audio_play_granular_at;
pub use crate::device::granular::acacia_audio_play_granular_attached;
pub use crate::device::granular::acacia_audio_voice_get_granular;
pub use crate::device::granular::acacia_audio_voice_get_granular_status;
pub use crate::device::granular::acacia_audio_voice_seek_granular;
pub use crate::device::granular::acacia_audio_voice_set_granular;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[cfg(feature = "dimension-2d")]
pub use crate::device::listener::{
    acacia_audio_listener2d_get_index, acacia_audio_listener2d_get_volume,
    acacia_audio_listener2d_get_weight, acacia_audio_listener2d_set_index,
    acacia_audio_listener2d_set_volume, acacia_audio_listener2d_set_weight,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[cfg(feature = "dimension-3d")]
pub use crate::device::listener::{
    acacia_audio_listener3d_get_index, acacia_audio_listener3d_get_volume,
    acacia_audio_listener3d_get_weight, acacia_audio_listener3d_set_index,
    acacia_audio_listener3d_set_volume, acacia_audio_listener3d_set_weight,
};
pub use crate::device::listeners::{
    acacia_audio_get_listener, acacia_audio_get_listeners, acacia_audio_set_listener,
    acacia_audio_voice_get_listeners, acacia_audio_voice_set_listeners,
};
pub use crate::device::mixer::{
    acacia_audio_mixer_get_bus_muted, acacia_audio_mixer_get_bus_paused,
    acacia_audio_mixer_get_bus_soloed, acacia_audio_mixer_get_bus_volume,
    acacia_audio_mixer_get_latency_compensation, acacia_audio_mixer_set_bus_muted,
    acacia_audio_mixer_set_bus_paused, acacia_audio_mixer_set_bus_soloed,
    acacia_audio_mixer_set_bus_volume, acacia_audio_mixer_set_latency_compensation,
};
pub use crate::device::modulation::acacia_audio_get_modulation_latency_frames;
pub use crate::device::monitor::acacia_audio_voice_monitor_acquire;
pub use crate::device::monitor::acacia_audio_voice_monitor_poll_marker;
pub use crate::device::monitor::acacia_audio_voice_monitor_read;
pub use crate::device::monitor::acacia_audio_voice_monitor_release;
pub use crate::device::options::FfiAudioPlayOptions;
pub use crate::device::oscillator::acacia_audio_play_oscillator;
pub use crate::device::oscillator::acacia_audio_play_oscillator_at;
pub use crate::device::oscillator::acacia_audio_play_oscillator_attached;
pub use crate::device::oscillator::acacia_audio_voice_get_oscillator;
pub use crate::device::oscillator::acacia_audio_voice_reset_oscillator_phase;
pub use crate::device::oscillator::acacia_audio_voice_set_oscillator;
pub use crate::device::pcm::acacia_audio_input_subscribe_pcm;
pub use crate::device::pcm::acacia_audio_mixer_subscribe_pcm;
pub use crate::device::pcm::acacia_audio_pcm_get_format;
pub use crate::device::pcm::acacia_audio_pcm_get_status;
pub use crate::device::pcm::acacia_audio_pcm_read;
pub use crate::device::pcm::acacia_audio_pcm_release;
pub use crate::device::pcm::acacia_audio_pcm_stop;
pub use crate::device::pcm::acacia_audio_voice_subscribe_pcm;
pub use crate::device::pcm_stream::acacia_audio_pcm_stream_finish;
pub use crate::device::pcm_stream::acacia_audio_pcm_stream_flush;
pub use crate::device::pcm_stream::acacia_audio_pcm_stream_get_status;
pub use crate::device::pcm_stream::acacia_audio_pcm_stream_open;
pub use crate::device::pcm_stream::acacia_audio_pcm_stream_release;
pub use crate::device::pcm_stream::acacia_audio_pcm_stream_try_resize_buffer;
pub use crate::device::pcm_stream::acacia_audio_pcm_stream_write;
pub use crate::device::placement::acacia_audio_voice_attach;
#[cfg(feature = "dimension-2d")]
pub use crate::device::placement::acacia_audio_voice_set_position2d;
#[cfg(feature = "dimension-3d")]
pub use crate::device::placement::acacia_audio_voice_set_position3d;
pub use crate::device::playback::acacia_audio_play;
#[cfg(feature = "dimension-3d")]
pub use crate::device::playback::acacia_audio_play_at;
#[cfg(feature = "dimension-2d")]
pub use crate::device::playback::acacia_audio_play_at_2d;
pub use crate::device::preset::{
    acacia_audio_bus_apply_preset, acacia_audio_bus_get_preset_error,
    acacia_audio_bus_get_preset_load_state, acacia_audio_voice_apply_preset,
    acacia_audio_voice_get_preset_error, acacia_audio_voice_get_preset_load_state,
};
pub use crate::device::recording::acacia_audio_input_start_recording;
pub use crate::device::recording::acacia_audio_mixer_start_recording;
pub use crate::device::recording::acacia_audio_recording_finish;
pub use crate::device::recording::acacia_audio_recording_get_format;
pub use crate::device::recording::acacia_audio_recording_get_status;
pub use crate::device::recording::acacia_audio_recording_release;
pub use crate::device::recording::acacia_audio_recording_set_paused;
pub use crate::device::recording::acacia_audio_recording_stop;
pub use crate::device::recording::acacia_audio_voice_start_recording;
pub use crate::device::reverb_zones::acacia_audio_reverb_zone_create;
pub use crate::device::reverb_zones::acacia_audio_reverb_zone_get;
pub use crate::device::reverb_zones::acacia_audio_reverb_zone_list;
pub use crate::device::reverb_zones::acacia_audio_reverb_zone_remove;
pub use crate::device::reverb_zones::acacia_audio_reverb_zone_set;
pub use crate::device::reverb_zones::acacia_audio_voice_get_reverb_level;
pub use crate::device::reverb_zones::acacia_audio_voice_set_reverb_level;
pub use crate::device::routing::acacia_audio_bus_clear_sidechain;
pub use crate::device::routing::acacia_audio_bus_get_send;
pub use crate::device::routing::acacia_audio_bus_remove_send;
pub use crate::device::routing::acacia_audio_bus_set_send;
pub use crate::device::routing::acacia_audio_bus_set_sidechain;
pub use crate::device::routing::acacia_audio_voice_get_send;
pub use crate::device::routing::acacia_audio_voice_remove_send;
pub use crate::device::routing::acacia_audio_voice_set_send;
pub use crate::device::schedule::acacia_audio_clock_schedule_beat;
pub use crate::device::schedule::acacia_audio_clock_schedule_quantized;
pub use crate::device::schedule::acacia_audio_schedule_read;
pub use crate::device::schedule::acacia_audio_schedule_release;
pub use crate::device::source_graph::acacia_audio_source_graph_create;
pub use crate::device::source_graph::acacia_audio_source_graph_read;
pub use crate::device::source_graph::acacia_audio_source_graph_validate;
pub use crate::device::source_graph_composition::acacia_audio_source_graph_compose;
pub use crate::device::source_graph_composition::acacia_audio_source_graph_preset;
pub use crate::device::source_graph_playback::acacia_audio_graph_replace;
pub use crate::device::source_graph_playback::acacia_audio_graph_replacement_state;
pub use crate::device::source_graph_playback::acacia_audio_graph_set_boolean;
pub use crate::device::source_graph_playback::acacia_audio_graph_set_float;
pub use crate::device::source_graph_playback::acacia_audio_graph_set_integer;
pub use crate::device::source_graph_playback::acacia_audio_graph_trigger;
pub use crate::device::source_graph_playback::acacia_audio_play_source_graph;
pub use crate::device::source_graph_playback::acacia_audio_play_source_graph_at;
pub use crate::device::source_graph_playback::acacia_audio_play_source_graph_attached;
pub use crate::device::source_graph_playback::acacia_audio_source_graph_prepare;
pub use crate::device::source_graph_playback::acacia_audio_source_graph_release;
pub use crate::device::spatial::{
    acacia_audio_voice_get_listener_occlusion, acacia_audio_voice_set_cone,
    acacia_audio_voice_set_listener_occlusion, acacia_audio_voice_set_occlusion,
};
pub use crate::device::status::acacia_audio_get_diagnostics;
pub use crate::device::status::acacia_audio_get_web_autoplay_resumed;
pub use crate::device::status::acacia_audio_reset_costs;
pub use crate::device::stream_buffers::acacia_audio_get_stream_buffer_status;
pub use crate::device::stream_buffers::acacia_audio_get_stream_buffers;
pub use crate::device::stream_buffers::acacia_audio_set_stream_buffers;
pub use crate::device::time_stretch::acacia_audio_voice_get_time_stretch;
pub use crate::device::time_stretch::acacia_audio_voice_get_time_stretch_lookahead;
pub use crate::device::time_stretch::acacia_audio_voice_set_tempo;
pub use crate::device::time_stretch::acacia_audio_voice_set_time_stretch;
pub use crate::device::time_stretch::acacia_audio_voice_set_transpose_semitones;
pub use crate::device::transport::acacia_audio_voice_get_loop_region;
pub use crate::device::transport::acacia_audio_voice_get_looping;
pub use crate::device::transport::acacia_audio_voice_seek;
pub use crate::device::transport::acacia_audio_voice_set_loop_region;
pub use crate::device::transport::acacia_audio_voice_set_looping;
pub use crate::device::transport::acacia_audio_voice_stop_at;
pub use crate::device::voice::{
    acacia_audio_voice_get_pan, acacia_audio_voice_get_playback_rate,
    acacia_audio_voice_get_position, acacia_audio_voice_get_state,
    acacia_audio_voice_get_tape_speed, acacia_audio_voice_get_volume,
    acacia_audio_voice_is_finished, acacia_audio_voice_key_off, acacia_audio_voice_pause,
    acacia_audio_voice_resume, acacia_audio_voice_set_pan, acacia_audio_voice_set_playback_rate,
    acacia_audio_voice_set_tape_speed, acacia_audio_voice_set_volume, acacia_audio_voice_stop,
};
pub use crate::device::voice_mix::acacia_audio_voice_get_mix_matrix_gains;
pub use crate::device::voice_mix::acacia_audio_voice_get_mix_matrix_info;
pub use crate::device::voice_mix::acacia_audio_voice_set_mix_matrix;
pub use crate::events::modulator_control::acacia_audio_bus_get_modulator;
pub use crate::events::modulator_control::acacia_audio_bus_set_modulator;
pub use crate::events::modulator_control::acacia_audio_modulator_get;
pub use crate::events::modulator_control::acacia_audio_modulator_release;
pub use crate::events::modulator_control::acacia_audio_modulator_remove;
pub use crate::events::modulator_control::acacia_audio_modulator_restart;
pub use crate::events::modulator_control::acacia_audio_voice_get_modulator;
pub use crate::events::modulator_control::acacia_audio_voice_set_modulator;
#[cfg(feature = "dimension-2d")]
pub use crate::events::source::{
    acacia_audio_source2d_add, acacia_audio_source2d_clear_sound, acacia_audio_source2d_get,
    acacia_audio_source2d_has_sound, acacia_audio_source2d_pause_all, acacia_audio_source2d_play,
    acacia_audio_source2d_resume_all, acacia_audio_source2d_set, acacia_audio_source2d_set_sound,
    acacia_audio_source2d_stop_all,
};
#[cfg(feature = "dimension-2d")]
pub use crate::events::source::{
    acacia_audio_source2d_get_attenuation_curve, acacia_audio_source2d_set_attenuation,
};
#[cfg(feature = "dimension-3d")]
pub use crate::events::source::{
    acacia_audio_source3d_add, acacia_audio_source3d_clear_sound, acacia_audio_source3d_get,
    acacia_audio_source3d_has_sound, acacia_audio_source3d_pause_all, acacia_audio_source3d_play,
    acacia_audio_source3d_resume_all, acacia_audio_source3d_set, acacia_audio_source3d_set_sound,
    acacia_audio_source3d_stop_all,
};
#[cfg(feature = "dimension-3d")]
pub use crate::events::source::{
    acacia_audio_source3d_get_attenuation_curve, acacia_audio_source3d_set_attenuation,
};
pub use acacia_audio_core::ffi::channels::{
    acacia_audio_layout_from_wave_mask, acacia_audio_layout_get_wave_mask,
    acacia_audio_layout_validate, acacia_audio_mix_matrix_default, acacia_audio_mix_matrix_process,
};
