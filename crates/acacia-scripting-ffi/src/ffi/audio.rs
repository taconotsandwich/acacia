const FFI_ERROR_BOOL: u8 = 255;

mod options;
pub use options::FfiAudioPlayOptions;
pub(crate) use options::{resolve_play_options, ResolvedAudioPlayOptions};

mod clip;
#[cfg(any(feature = "internal-core2d", feature = "internal-core3d"))]
pub(crate) use clip::resolve_audio_clip_asset;
pub(crate) use clip::{resolve_audio_clip_handle, ResolvedAudioClip};
#[cfg(test)]
pub(crate) use clip::{StreamingDecodeMode, STREAMING_DECODE_MODE};

mod voice;
pub(crate) use voice::play_resolved_voice;

mod playback;
pub use playback::acacia_audio_play;
#[cfg(feature = "internal-core3d")]
pub use playback::acacia_audio_play_at;
#[cfg(feature = "internal-core2d")]
pub use playback::acacia_audio_play_at_2d;

mod global;
pub use global::{
    acacia_audio_get_dsp_time, acacia_audio_get_master_volume, acacia_audio_get_paused,
    acacia_audio_get_speed_of_sound, acacia_audio_set_master_volume, acacia_audio_set_paused,
    acacia_audio_set_speed_of_sound,
};

#[cfg(any(feature = "internal-core2d", feature = "internal-core3d"))]
mod listener;
#[cfg(feature = "internal-core2d")]
pub use listener::{acacia_audio_listener2d_get_volume, acacia_audio_listener2d_set_volume};
#[cfg(feature = "internal-core3d")]
pub use listener::{acacia_audio_listener3d_get_volume, acacia_audio_listener3d_set_volume};

#[cfg(all(test, feature = "internal-core2d", feature = "internal-core3d"))]
mod tests;
