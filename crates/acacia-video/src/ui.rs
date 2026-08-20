//! UI integration for the `<Video>` element.
//!
//! Two exclusive systems wire video into the existing UI paint pipeline:
//!
//! * [`ui_video_system`] (LateUpdate) scans each canvas DOM for `<video>`
//!   nodes, keeps a [`VideoPlayback`] per node in sync with its attributes
//!   (`src`, `loop`, `autoplay`, `playback-speed`, `data-playing`), advances
//!   the playback clock, and marks the node so the painter draws a quad.
//! * [`video_ui_bind_system`] (PreRender) uploads each changed frame into that
//!   surface's keyed UI texture.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime};

use crate::clip::VideoClip;
use crate::decode::VideoFrame;
use crate::events::{VideoEvent, VideoEventKind};
use crate::instance::{PlaybackState, SurfaceId, VideoPlayback, VideoState};
use crate::stream::StreamState;
use acacia_app::Time;
use acacia_core::AssetId;
use acacia_ecs::{Resource, World};
use acacia_loader::{AssetError, AssetServer, Handle, HandleState};
use acacia_ui::{DomNode, UiDocumentStore};
use acacia_ui_layout::DirtyFlags;
use uuid::Uuid;

pub use bind::video_ui_bind_system;
pub(crate) use bind::VideoUiScratch;
use bind::{restore_background, set_background_sentinel, video_sentinel};

mod bind;

/// Tag (lowercased by html5ever) of the video element.
const VIDEO_TAG: &str = "video";

#[derive(Clone, Debug, PartialEq, Eq)]
struct SourceFingerprint {
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone, Debug)]
struct FailedSource {
    src: String,
    fingerprint: Option<SourceFingerprint>,
    attempts: u8,
    retry_at: Instant,
}

impl FailedSource {
    fn capture(src: &str, attempts: u8) -> Self {
        let multiplier = 1u32 << u32::from(attempts.min(5));
        Self {
            src: src.to_string(),
            fingerprint: source_fingerprint(src),
            attempts,
            retry_at: Instant::now() + Duration::from_millis(250).saturating_mul(multiplier),
        }
    }

    fn is_same_source(&self, src: &str) -> bool {
        self.src == src && self.fingerprint == source_fingerprint(src)
    }
}

/// Per-surface FFmpeg workers, polled in `LateUpdate` and uploaded in
/// `PreRender` without blocking either phase on decode work.
#[derive(Default)]
pub struct UiVideoStreams {
    map: HashMap<SurfaceId, StreamState>,
    failures: HashMap<SurfaceId, FailedSource>,
}

impl Resource for UiVideoStreams {}

impl UiVideoStreams {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn current_for(&self, id: SurfaceId) -> Option<&VideoFrame> {
        self.map.get(&id).and_then(|s| s.current())
    }

    fn current_with_revision(&self, id: SurfaceId) -> Option<(&VideoFrame, u64)> {
        let stream = self.map.get(&id)?;
        Some((stream.current()?, stream.revision()))
    }

    fn sweep(&mut self, live: &HashSet<SurfaceId>) {
        self.map.retain(|id, _| live.contains(id));
        self.failures.retain(|id, _| live.contains(id));
    }
}

fn source_fingerprint(src: &str) -> Option<SourceFingerprint> {
    let metadata = std::fs::metadata(src).ok()?;
    Some(SourceFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn state_str(state: PlaybackState) -> &'static str {
    match state {
        PlaybackState::Stopped => "stopped",
        PlaybackState::Playing => "playing",
        PlaybackState::Paused => "paused",
    }
}

/// Set (or replace) a DOM node attribute.
fn set_node_attr(node: &mut DomNode, key: &str, value: String) {
    if let Some(existing) = node.attributes.iter_mut().find(|(k, _)| k == key) {
        existing.1 = value;
    } else {
        node.attributes.push((key.to_string(), value));
    }
}

/// Remove a DOM node attribute, returning its value if present (one-shot reads).
fn take_node_attr(node: &mut DomNode, key: &str) -> Option<String> {
    let pos = node.attributes.iter().position(|(k, _)| k == key)?;
    Some(node.attributes.remove(pos).1)
}

fn clear_transport_status(node: &mut DomNode) {
    node.attributes
        .retain(|(key, _)| key != "data-position" && key != "data-duration");
}

/// Resolve a catalog key first, with direct filesystem paths reserved for
/// external/development sources that are not present in the catalog.
fn load_clip(server: &AssetServer, src: &str) -> Result<(Handle<VideoClip>, bool), String> {
    match server.load_key::<VideoClip>(src) {
        Ok(handle) => {
            let handle = if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                server.retry::<VideoClip>(handle.id())
            } else {
                handle
            };
            return Ok((handle, false));
        }
        Err(AssetError::NotFound(_)) => {}
        Err(error) => return Err(format!("load video asset '{src}': {error}")),
    }

    let bytes = std::fs::read(src).map_err(|e| format!("read '{src}': {e}"))?;
    let namespace = Uuid::new_v5(&Uuid::NAMESPACE_URL, b"acacia://runtime/video");
    let id = AssetId::from_uuid(Uuid::new_v5(&namespace, &bytes));
    let handle = server.load_from_bytes::<VideoClip>(id, &bytes);
    if handle.state() == HandleState::Failed {
        let detail = handle
            .error()
            .map(|error| error.to_string())
            .unwrap_or_else(|| "unknown loader error".to_string());
        drop(handle);
        server.release(id);
        return Err(format!("decode '{src}' failed: {detail}"));
    }
    Ok((handle, true))
}

#[cfg(feature = "audio")]
type OptionalAudioState<'a> = Option<&'a acacia_audio::AudioState>;
#[cfg(not(feature = "audio"))]
type OptionalAudioState<'a> = ();

fn remove_playback(
    state: &mut VideoState,
    id: SurfaceId,
    server: &AssetServer,
    audio_state: OptionalAudioState<'_>,
) {
    let Some(mut playback) = state.playbacks.remove(&id) else {
        return;
    };
    #[cfg(feature = "audio")]
    crate::audio_route::stop_audio(&mut playback, audio_state);
    #[cfg(not(feature = "audio"))]
    let _ = audio_state;
    let asset_id = playback.clip.id();
    let release_transient = playback.transient_asset
        && !state
            .playbacks
            .values()
            .any(|other| other.transient_asset && other.clip.id() == asset_id);
    drop(playback);
    if release_transient {
        server.release(asset_id);
    }
}

/// LateUpdate: reconcile `<video>` DOM nodes with their playbacks and advance
/// the playback clocks.
pub fn ui_video_system(world: &mut World) {
    let dt = world
        .get_resource::<Time>()
        .map_or(0.0, |t| f64::from(t.delta_secs()));

    let server_ptr: *const AssetServer = match world.get_resource::<AssetServer>() {
        Some(server) => &*server,
        None => return,
    };
    let state_ptr: *mut VideoState = match world.get_resource_mut::<VideoState>() {
        Some(state) => state,
        None => return,
    };
    let streams_ptr: *mut UiVideoStreams = match world.get_resource_mut::<UiVideoStreams>() {
        Some(streams) => streams,
        None => return,
    };
    // Audio is optional: route PCM + read the master clock only if both the
    // audio engine and clock are installed (else fall back to the dt clock).
    #[cfg(feature = "audio")]
    let audio_state_ptr: Option<*const acacia_audio::AudioState> = world
        .get_resource::<acacia_audio::AudioState>()
        .map(|s| &*s as *const _);
    #[cfg(feature = "audio")]
    let audio_clock_ptr: Option<*const acacia_audio::AudioClock> = world
        .get_resource::<acacia_audio::AudioClock>()
        .map(|c| &*c as *const _);
    let mut scratch = world
        .remove_resource::<VideoUiScratch>()
        .unwrap_or_default();
    scratch.seen_surfaces.clear();

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        world.insert_resource(scratch);
        return;
    };

    // SAFETY: AssetServer, VideoState, UiVideoStreams, UiDocumentStore,
    // AudioState and AudioClock are distinct resources occupying separate slots;
    // we never borrow the same one twice, and only VideoState and UiVideoStreams
    // are mutated through their pointers.
    let server = unsafe { &*server_ptr };
    let state = unsafe { &mut *state_ptr };
    let streams = unsafe { &mut *streams_ptr };
    #[cfg(feature = "audio")]
    let audio_state = audio_state_ptr.map(|p| unsafe { &*p });
    #[cfg(feature = "audio")]
    let audio_clock = audio_clock_ptr.map(|p| unsafe { &*p });
    #[cfg(not(feature = "audio"))]
    let audio_state = ();

    for (&entity, canvas) in store.iter_mut() {
        for i in 0..canvas.dom.nodes.len() {
            if canvas.dom.nodes[i].tag != VIDEO_TAG {
                continue;
            }
            let id: SurfaceId = (entity, i as u32);
            scratch.seen_surfaces.insert(id);
            let surface_key = scratch.key_for(id);

            let attrs = &canvas.dom.nodes[i].attributes;
            let src = attr(attrs, "src").unwrap_or("").to_string();
            let looping = attr(attrs, "loop") == Some("true");
            let autoplay = attr(attrs, "autoplay") == Some("true");
            let speed = attr(attrs, "playback-speed")
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|speed| speed.is_finite())
                .unwrap_or(1.0);
            let playing_attr = attr(attrs, "data-playing").map(str::to_owned);

            if src.is_empty() {
                remove_playback(state, id, server, audio_state);
                streams.map.remove(&id);
                streams.failures.remove(&id);
                scratch.uploaded_revisions.remove(&surface_key);
                restore_background(&mut canvas.dom, i, id, &mut scratch.previous_backgrounds);
                clear_transport_status(&mut canvas.dom.nodes[i]);
                set_node_attr(
                    &mut canvas.dom.nodes[i],
                    "data-state",
                    "stopped".to_string(),
                );
                continue;
            }

            let failure_attempt = match streams.failures.get(&id) {
                Some(failure) if failure.is_same_source(&src) => {
                    if Instant::now() < failure.retry_at {
                        continue;
                    }
                    failure.attempts.saturating_add(1)
                }
                _ => 0,
            };
            streams.failures.remove(&id);

            // (Re)create the playback when missing or when `src` changed.
            let needs_load = state.playbacks.get(&id).is_none_or(|pb| pb.src != src);
            if needs_load {
                streams.map.remove(&id);
                streams.failures.remove(&id);
                scratch.uploaded_revisions.remove(&surface_key);
                remove_playback(state, id, server, audio_state);
                match load_clip(server, &src) {
                    Ok((handle, transient_asset)) => {
                        let mut pb = VideoPlayback::new(handle, src.clone());
                        pb.transient_asset = transient_asset;
                        if autoplay {
                            pb.state = PlaybackState::Playing;
                        }
                        state.playbacks.insert(id, pb);
                        set_background_sentinel(
                            &mut canvas.dom,
                            i,
                            id,
                            surface_key,
                            &mut scratch.previous_backgrounds,
                        );
                    }
                    Err(message) => {
                        state.events.push(VideoEvent {
                            entity,
                            dom_index: i as u32,
                            kind: VideoEventKind::Error(message),
                        });
                        state.playbacks.remove(&id);
                        streams
                            .failures
                            .insert(id, FailedSource::capture(&src, failure_attempt));
                        restore_background(
                            &mut canvas.dom,
                            i,
                            id,
                            &mut scratch.previous_backgrounds,
                        );
                        clear_transport_status(&mut canvas.dom.nodes[i]);
                        set_node_attr(&mut canvas.dom.nodes[i], "data-state", "error".to_string());
                        continue;
                    }
                }
            }

            let sentinel = video_sentinel(surface_key);
            if state.playbacks.contains_key(&id)
                && attr(&canvas.dom.nodes[i].attributes, "style:background-image")
                    != Some(sentinel.as_str())
            {
                scratch.previous_backgrounds.remove(&id);
                set_background_sentinel(
                    &mut canvas.dom,
                    i,
                    id,
                    surface_key,
                    &mut scratch.previous_backgrounds,
                );
            }

            let mut playback_failed = false;
            {
                let Some(pb) = state.playbacks.get_mut(&id) else {
                    continue;
                };
                let mut stream_seek = false;
                pb.looping = looping;
                pb.speed = speed.max(0.0);
                apply_play_state(pb, playing_attr.as_deref());

                match pb.clip.state() {
                    HandleState::Failed | HandleState::Missing => {
                        let detail = pb
                            .clip
                            .error()
                            .map(|error| error.to_string())
                            .unwrap_or_else(|| "video asset is missing".to_string());
                        state.events.push(VideoEvent {
                            entity,
                            dom_index: i as u32,
                            kind: VideoEventKind::Error(format!(
                                "load video asset '{src}' failed: {detail}"
                            )),
                        });
                        pb.state = PlaybackState::Stopped;
                        playback_failed = true;
                        streams
                            .failures
                            .insert(id, FailedSource::capture(&src, failure_attempt));
                        set_node_attr(&mut canvas.dom.nodes[i], "data-state", "error".to_string());
                        #[cfg(feature = "audio")]
                        crate::audio_route::stop_audio(pb, audio_state);
                    }
                    HandleState::NotLoaded | HandleState::Loading => {
                        streams.map.remove(&id);
                        scratch.uploaded_revisions.remove(&surface_key);
                        #[cfg(feature = "audio")]
                        crate::audio_route::stop_audio(pb, audio_state);
                        clear_transport_status(&mut canvas.dom.nodes[i]);
                        set_node_attr(
                            &mut canvas.dom.nodes[i],
                            "data-state",
                            "loading".to_string(),
                        );
                        continue;
                    }
                    HandleState::Loaded => {}
                }

                if !playback_failed {
                    let Some(clip) = pb.clip.get() else {
                        continue;
                    };
                    if streams
                        .map
                        .get(&id)
                        .is_some_and(|stream| !stream.matches_clip(&clip))
                    {
                        streams.map.remove(&id);
                        scratch.uploaded_revisions.remove(&surface_key);
                        #[cfg(feature = "audio")]
                        crate::audio_route::stop_audio(pb, audio_state);
                    }
                    // Setting play after a completed non-looping run starts from
                    // the beginning rather than immediately ending again.
                    if pb.state == PlaybackState::Playing
                        && clip.duration.is_finite()
                        && clip.duration > 0.0
                        && pb.clock >= clip.duration
                    {
                        pb.seek(0.0, clip.duration);
                        stream_seek = true;
                        #[cfg(feature = "audio")]
                        crate::audio_route::reset_audio_after_seek(pb, audio_state);
                    }

                    if let Some(seek_str) = take_node_attr(&mut canvas.dom.nodes[i], "data-seek") {
                        if let Ok(secs) = seek_str.parse::<f64>() {
                            pb.seek(secs, clip.duration);
                            stream_seek = true;
                            #[cfg(feature = "audio")]
                            crate::audio_route::reset_audio_after_seek(pb, audio_state);
                        }
                        canvas.dom.mark_dirty(i as u32, DirtyFlags::PAINT_DIRTY);
                    }

                    #[cfg(feature = "audio")]
                    let master_seconds = crate::audio_route::route_audio_and_master(
                        pb,
                        &clip,
                        surface_key,
                        audio_state,
                        audio_clock,
                    );
                    #[cfg(not(feature = "audio"))]
                    let master_seconds: Option<f64> = None;

                    let lifecycle = pb.advance_synced(master_seconds, dt, clip.duration);
                    let ended = lifecycle
                        .iter()
                        .any(|kind| matches!(kind, VideoEventKind::Ended));
                    for kind in lifecycle {
                        state.events.push(VideoEvent {
                            entity,
                            dom_index: i as u32,
                            kind,
                        });
                    }

                    if ended {
                        pb.started_emitted = false;
                        set_node_attr(
                            &mut canvas.dom.nodes[i],
                            "data-playing",
                            "false".to_string(),
                        );
                        #[cfg(feature = "audio")]
                        crate::audio_route::stop_audio(pb, audio_state);
                    }

                    let stream_result = match streams.map.entry(id) {
                        Entry::Occupied(mut entry) => {
                            let stream = entry.get_mut();
                            let request = if stream_seek {
                                stream.seek_frame(pb.clock)
                            } else {
                                stream.poll_frame(pb.clock)
                            };
                            request.map(|_| stream.current().is_some())
                        }
                        Entry::Vacant(entry) => match StreamState::for_clip(clip.clone()) {
                            Ok(mut stream) => {
                                let result = stream
                                    .poll_frame(pb.clock)
                                    .map(|_| stream.current().is_some());
                                if result.is_ok() {
                                    entry.insert(stream);
                                }
                                result
                            }
                            Err(error) => Err(error),
                        },
                    };
                    match stream_result {
                        Err(error) => {
                            state.events.push(VideoEvent {
                                entity,
                                dom_index: i as u32,
                                kind: VideoEventKind::Error(error.to_string()),
                            });
                            pb.state = PlaybackState::Stopped;
                            playback_failed = true;
                            streams.map.remove(&id);
                            streams
                                .failures
                                .insert(id, FailedSource::capture(&src, failure_attempt));
                            set_node_attr(
                                &mut canvas.dom.nodes[i],
                                "data-state",
                                "error".to_string(),
                            );
                            #[cfg(feature = "audio")]
                            crate::audio_route::stop_audio(pb, audio_state);
                        }
                        Ok(has_frame) => {
                            if has_frame
                                && pb.state == PlaybackState::Playing
                                && !pb.started_emitted
                            {
                                state.events.push(VideoEvent {
                                    entity,
                                    dom_index: i as u32,
                                    kind: VideoEventKind::Started,
                                });
                                pb.started_emitted = true;
                            }
                            let node = &mut canvas.dom.nodes[i];
                            set_node_attr(node, "data-position", format!("{:.6}", pb.clock));
                            set_node_attr(node, "data-duration", format!("{:.6}", clip.duration));
                            set_node_attr(node, "data-state", state_str(pb.state).to_string());
                        }
                    }
                }
            }

            if playback_failed {
                remove_playback(state, id, server, audio_state);
                scratch.uploaded_revisions.remove(&surface_key);
                restore_background(&mut canvas.dom, i, id, &mut scratch.previous_backgrounds);
                clear_transport_status(&mut canvas.dom.nodes[i]);
            }
        }
    }

    let removed: Vec<SurfaceId> = state
        .playbacks
        .keys()
        .filter(|id| !scratch.seen_surfaces.contains(id))
        .copied()
        .collect();
    for id in removed {
        remove_playback(state, id, server, audio_state);
        let (entity, dom_index) = id;
        if let Some(canvas) = store.get_mut(entity) {
            if (dom_index as usize) < canvas.dom.nodes.len() {
                restore_background(
                    &mut canvas.dom,
                    dom_index as usize,
                    id,
                    &mut scratch.previous_backgrounds,
                );
            }
        }
    }
    streams.sweep(&scratch.seen_surfaces);
    scratch
        .surface_keys
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch
        .previous_backgrounds
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch.seen_surfaces.clear();
    world.insert_resource(scratch);
}

/// Apply the `data-playing` command. `Started` is emitted only after the first
/// frame is decoded successfully.
fn apply_play_state(pb: &mut VideoPlayback, playing_attr: Option<&str>) {
    match playing_attr {
        Some("true") => {
            if pb.state != PlaybackState::Playing {
                pb.state = PlaybackState::Playing;
            }
        }
        Some("false") => {
            if pb.state == PlaybackState::Playing {
                pb.state = PlaybackState::Paused;
            }
        }
        Some("stopped") => {
            pb.state = PlaybackState::Stopped;
            pb.clock = 0.0;
            pb.audio_loop_index = 0;
            pb.started_emitted = false;
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "tests/ui/mod.rs"]
mod tests;
