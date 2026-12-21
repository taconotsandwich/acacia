//! Engine-facing clip decoding, ABI code conversions, and backend selection
//! accessors that sit outside the game script API.

use std::sync::Arc;

use acacia_loader::AssetError;

use crate::clip::{VideoClip, VideoMetadata};
use crate::decode::registry::{BackendId, Selection};
use crate::decode::{VideoAudioMetadata, VideoError, VideoFrame};
use crate::error::{VideoErrorCategory, VideoPlaybackError};
use crate::events::VideoEventKind;
use crate::format::{VideoCodec, VideoContainer};
use crate::presentation::VideoFit;
use crate::session::{VideoPlaybackState, VideoReadiness};
use crate::snapshot::VideoSnapshot;
use crate::source::VideoSource;

/// Load compressed container bytes through the engine's own decoder.
pub fn video_clip_from_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
    VideoClip::from_bytes_internal(bytes)
}

/// Borrow the compressed byte source behind `clip`.
pub fn video_clip_source(clip: &VideoClip) -> &Arc<dyn VideoSource> {
    clip.source_internal()
}

/// Snapshot the container metadata of `clip`.
pub fn video_clip_metadata(clip: &VideoClip) -> VideoMetadata {
    clip.metadata_internal()
}

/// Borrow the compressed soundtrack description of `clip`, if any.
pub fn video_clip_audio(clip: &VideoClip) -> Option<&VideoAudioMetadata> {
    clip.audio_internal()
}

/// Decode the first frame of `clip` for editor thumbnails and still previews.
pub fn video_clip_poster_frame(clip: &VideoClip) -> Option<VideoFrame> {
    clip.poster_frame_internal()
}

/// Video codec of `clip`.
pub fn video_clip_codec(clip: &VideoClip) -> &VideoCodec {
    &clip.codec
}

/// Container format of `clip`.
pub fn video_clip_container(clip: &VideoClip) -> &VideoContainer {
    &clip.container
}

/// Stable ABI code for `category`.
pub fn video_error_category_code(category: VideoErrorCategory) -> u8 {
    category.code_internal()
}

/// Construct a [`VideoPlaybackError`] from a decoder [`VideoError`] and optional backend.
pub fn video_playback_error_decode(error: &VideoError, backend: Option<BackendId>) -> VideoPlaybackError {
    VideoPlaybackError::decode_internal(error, backend)
}

/// Which decode backend produced `error`, if any.
pub fn video_playback_error_backend(error: &VideoPlaybackError) -> Option<BackendId> {
    error.backend_internal()
}

/// Stable ABI code for `kind`.
pub fn video_event_kind_code(kind: &VideoEventKind) -> u8 {
    kind.code_internal()
}

/// Stable ABI code for `fit`.
pub fn video_fit_code(fit: VideoFit) -> u8 {
    fit.code_internal()
}

/// Decode a [`VideoFit`] from its stable ABI code.
pub fn video_fit_from_code(code: u8) -> Option<VideoFit> {
    VideoFit::from_code_internal(code)
}

/// Stable ABI code for `state`.
pub fn video_playback_state_code(state: VideoPlaybackState) -> u8 {
    state.code_internal()
}

/// Stable ABI code for `readiness`.
pub fn video_readiness_code(readiness: VideoReadiness) -> u8 {
    readiness.code_internal()
}

/// Borrow the backend selection recorded on `snapshot`, if a decoder has opened.
pub fn video_snapshot_selection(snapshot: &VideoSnapshot) -> Option<&Selection> {
    snapshot.selection.as_ref()
}
