use std::sync::Arc;

use acacia_scripting_core::assets::loaded_asset;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use crate::AudioClip;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamingDecodeMode {
    DecodeOnPlay,
}

pub const STREAMING_DECODE_MODE: StreamingDecodeMode = StreamingDecodeMode::DecodeOnPlay;

pub(crate) fn resolve_audio_clip_handle(handle: u64) -> Result<Arc<AudioClip>, StatusCode> {
    if handle == 0 {
        set_last_error("audio asset handle is empty");
        return Err(StatusCode::InvalidArgument);
    }
    let Some(clip) = loaded_asset::<AudioClip>(handle) else {
        set_last_error("audio asset handle is not a loaded AudioClipAsset");
        return Err(StatusCode::InvalidArgument);
    };
    resolve_audio_clip_asset(clip)
}

pub(crate) fn resolve_audio_clip_asset(clip: Arc<AudioClip>) -> Result<Arc<AudioClip>, StatusCode> {
    if !clip.load_type_matches_data() {
        set_last_error("audio clip load type does not match clip data");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(clip)
}
