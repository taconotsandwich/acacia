mod attenuation;
mod core;
mod data;
#[cfg(feature = "dimension-2d")]
use core::AudioSource2DDomain;
#[cfg(feature = "dimension-3d")]
use core::AudioSource3DDomain;
use core::{
    audio_source_add, audio_source_clear_sound, audio_source_has_sound, audio_source_play,
    audio_source_set_sound, audio_source_stop_all, update_all_source_voices,
};
use data::{audio_source_get, audio_source_set};

mod exports;
#[cfg(feature = "dimension-2d")]
pub use exports::{
    acacia_audio_source2d_add, acacia_audio_source2d_clear_sound, acacia_audio_source2d_get,
    acacia_audio_source2d_has_sound, acacia_audio_source2d_pause_all, acacia_audio_source2d_play,
    acacia_audio_source2d_resume_all, acacia_audio_source2d_set, acacia_audio_source2d_set_sound,
    acacia_audio_source2d_stop_all,
};
#[cfg(feature = "dimension-3d")]
pub use exports::{
    acacia_audio_source3d_add, acacia_audio_source3d_clear_sound, acacia_audio_source3d_get,
    acacia_audio_source3d_has_sound, acacia_audio_source3d_pause_all, acacia_audio_source3d_play,
    acacia_audio_source3d_resume_all, acacia_audio_source3d_set, acacia_audio_source3d_set_sound,
    acacia_audio_source3d_stop_all,
};

#[cfg(feature = "dimension-2d")]
pub use attenuation::{
    acacia_audio_source2d_get_attenuation_curve, acacia_audio_source2d_set_attenuation,
};

#[cfg(feature = "dimension-3d")]
pub use attenuation::{
    acacia_audio_source3d_get_attenuation_curve, acacia_audio_source3d_set_attenuation,
};
