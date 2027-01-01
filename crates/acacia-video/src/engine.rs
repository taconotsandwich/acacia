//! Engine-facing clip decoding, ABI code conversions, backend selection
//! accessors, and the `VideoState` operations the presenter, the C ABI and the
//! editor perform, all outside the game script API.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use acacia_core::{AssetId, AssetRef, Entity};
use acacia_loader::AssetError;

use crate::clip::{VideoClip, VideoMetadata};
use crate::control::VideoSurface;
use crate::decode::budget::DecodeBudget;
use crate::decode::registry::{BackendId, Selection};
use crate::decode::{VideoAudioMetadata, VideoError, VideoFrame};
use crate::error::{VideoErrorCategory, VideoPlaybackError};
use crate::events::VideoEventKind;
use crate::filesystem::FilesystemSources;
use crate::format::{VideoCodec, VideoContainer};
use crate::instance::{SourceRequest, VideoState, VideoSurfaceId, VideoSurfaceToken};
use crate::session::{PlaybackSession, VideoPlaybackState, VideoReadiness};
use crate::snapshot::VideoSnapshot;
use crate::source::VideoSource;

/// The token of the surface the UI element `element` presents, for an ABI
/// caller that holds the element by its entity.
pub fn video_surface_of_element(state: &VideoState, element: Entity) -> Option<VideoSurfaceToken> {
    state.surface_of_element(element).map(VideoSurfaceId::token)
}

/// The surface `token` names, ready to be driven, for an ABI caller that
/// holds the token an event carried. `None` once the document no longer holds
/// the surface.
pub fn video_surface(state: &mut VideoState, token: VideoSurfaceToken) -> Option<VideoSurface<'_>> {
    state.surface(token)
}

/// Read the surface `token` names at one instant, without a session or not.
pub fn video_snapshot(state: &VideoState, token: VideoSurfaceToken) -> Option<VideoSnapshot> {
    state.snapshot(token)
}

/// Every live playback session in this world, keyed by the surface it plays
/// on.
pub fn video_sessions(state: &VideoState) -> &HashMap<VideoSurfaceId, PlaybackSession> {
    &state.sessions
}

/// Approve every path under `root` as a `<video>` source in this world. The
/// editor calls this with the project directory; a shipped player never does.
pub fn video_allow_filesystem_root(state: &mut VideoState, root: impl AsRef<Path>) {
    state.allow_filesystem_root(root);
}

/// Which filesystem paths this world's `<video>` elements may read from after
/// a catalog miss.
pub fn video_filesystem_sources(state: &VideoState) -> &FilesystemSources {
    state.filesystem_sources()
}

/// The decode budget every session in this world opens against.
pub fn video_budget(state: &VideoState) -> Arc<DecodeBudget> {
    state.budget()
}

/// Install `session` as the next source of the surface `id`, counting its
/// generation the way the presenter does.
pub fn video_open(state: &mut VideoState, id: VideoSurfaceId, session: PlaybackSession) {
    state.open(id, session);
}

/// Note that the UI element `element` presents the surface `id`, as the
/// presenter does every frame.
pub fn video_observe(state: &mut VideoState, id: &VideoSurfaceId, element: Entity) {
    state.observe(id, element);
}

/// Record why the surface `id` has no picture.
pub fn video_fail(state: &mut VideoState, id: &VideoSurfaceId, error: VideoPlaybackError) {
    state.fail(id, error);
}

/// Queue an event for the surface `id`, stamped with its current generation.
pub fn video_raise(state: &mut VideoState, id: &VideoSurfaceId, kind: VideoEventKind) {
    state.raise(id, kind);
}

/// The source asked for through the API for the surface `id`, if one still
/// stands.
pub fn video_source_request<'a>(state: &'a VideoState, id: &VideoSurfaceId) -> Option<&'a SourceRequest> {
    state.source_request(id)
}

/// The clip an ABI caller names by the 16 big-endian bytes of its asset id.
pub fn video_clip_ref(id: [u8; 16]) -> AssetRef<VideoClip> {
    AssetRef::new(AssetId::from_uuid(uuid::Uuid::from_bytes(id)))
}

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

/// The mixer bus a C ABI call passes as `raw`.
#[cfg(feature = "audio")]
pub fn audio_bus(raw: u32) -> acacia_audio::AudioBusId {
    acacia_audio::engine::RawId::from_raw(raw)
}

/// What the C ABI passes for `bus`.
#[cfg(feature = "audio")]
pub fn audio_bus_code(bus: acacia_audio::AudioBusId) -> u32 {
    acacia_audio::engine::RawId::raw(bus)
}

/// The priority a C ABI call passes as `raw`.
#[cfg(feature = "audio")]
pub fn audio_priority(raw: u8) -> acacia_audio::AudioPriority {
    acacia_audio::AudioPriority::new(raw)
}
