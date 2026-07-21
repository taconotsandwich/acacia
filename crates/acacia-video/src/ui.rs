//! UI integration for the `<Video>` element.
//!
//! Two exclusive systems wire video into the existing UI paint pipeline:
//!
//! * [`ui_video_system`] (LateUpdate) scans each canvas DOM for `<video>`
//!   nodes, keeps a [`VideoPlayback`] per node in sync with its attributes
//!   (`src`, `loop`, `autoplay`, `playback-speed`, `data-playing`), advances
//!   the playback clock, and marks the node so the painter draws a quad.
//! * [`video_ui_bind_system`] (PreRender) uploads the active playback's current
//!   frame into the UI's background-image texture slot.
//!
//! Because the UI image pipeline currently exposes a single global texture slot
//! ("MVP: single image"), only one `<video>` can be presented at a time. The
//! `<video>` node attributes carry all control state, so no bespoke FFI is
//! needed — C# drives playback through the existing attribute FFI.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use acacia_app::Time;
use acacia_core::AssetId;
use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_ui::{DomNode, DomTree, UiDocumentStore};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes, UiSurfaceRgbaUpload};
use uuid::Uuid;

use crate::clip::VideoClip;
use crate::decode::VideoFrame;
use crate::events::{VideoEvent, VideoEventKind};
use crate::instance::{PlaybackState, SurfaceId, VideoPlayback, VideoState};
use crate::stream::StreamState;

/// Tag (lowercased by html5ever) of the video element.
const VIDEO_TAG: &str = "video";

#[derive(Debug, Default)]
pub(crate) struct VideoUiScratch {
    seen_surfaces: HashSet<SurfaceId>,
    live_surface_keys: HashSet<u32>,
}

impl Resource for VideoUiScratch {}

impl VideoUiScratch {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

/// Per-surface streaming decode state for `<video>` surfaces whose clip is a
/// [`VideoSource::Compressed`](crate::clip::VideoSource::Compressed) source.
///
/// The clock is advanced in [`ui_video_system`] (LateUpdate) and the frame is
/// uploaded in [`video_ui_bind_system`] (PreRender), so the current frame must
/// persist between the two systems. It lives here, keyed by [`SurfaceId`]
/// (mirroring [`VideoState::playbacks`]); advancing the decoder in LateUpdate
/// keeps decode work off the PreRender bind path.
#[derive(Default)]
pub struct UiVideoStreams {
    /// surface -> live streaming decode position
    map: HashMap<SurfaceId, StreamState>,
}

impl Resource for UiVideoStreams {}

impl UiVideoStreams {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of live streaming decoders (for tests/introspection).
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The frame currently held for surface `id`'s streaming decode, if any.
    pub fn current_for(&self, id: SurfaceId) -> Option<&VideoFrame> {
        self.map.get(&id).and_then(|s| s.current())
    }

    /// Drop streams for surfaces no longer present in `live` (dropping a
    /// [`StreamState`] drops its decoder and deletes the decoder's temp file).
    fn sweep(&mut self, live: &HashSet<SurfaceId>) {
        self.map.retain(|id, _| live.contains(id));
    }
}

/// A stable, non-zero texture key for a video surface. The painter binds image
/// batches by key, so each `<video>` node samples its own GPU texture. The top
/// bit is set so video keys never collide with the static background-image slot
/// (key 0). Collisions between distinct surfaces within a frame are
/// astronomically unlikely and would only mis-route a texture, not crash.
fn surface_key(id: SurfaceId) -> u32 {
    let (entity, dom) = id;
    let h = entity.index().wrapping_mul(2_654_435_761)
        ^ entity.generation().wrapping_mul(2_246_822_519)
        ^ dom.wrapping_mul(40_503);
    0x8000_0000 | (h & 0x7fff_ffff)
}

/// The `background-image` sentinel for a video surface. Any non-empty CSS value
/// makes the painter emit the node's quad; the `video:<key>` form additionally
/// tells the paint pipeline which texture to bind.
fn video_sentinel(key: u32) -> String {
    format!("url(\"video:{key}\")")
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

/// Resolve a `src` to a decoded clip handle by reading the file and decoding it
/// synchronously through the registered `VideoClipLoader`.
fn load_clip(server: &AssetServer, src: &str) -> Result<Handle<VideoClip>, String> {
    let bytes = std::fs::read(src).map_err(|e| format!("read '{src}': {e}"))?;
    let id = AssetId::from_uuid(Uuid::new_v5(&Uuid::NAMESPACE_URL, src.as_bytes()));
    let handle = server.load_from_bytes::<VideoClip>(id, &bytes);
    if handle.state() == HandleState::Failed {
        return Err(format!("decode '{src}' failed"));
    }
    Ok(handle)
}

/// LateUpdate: reconcile `<video>` DOM nodes with their playbacks and advance
/// the playback clocks.
pub fn ui_video_system(world: &mut World) {
    let dt = world
        .get_resource::<Time>()
        .map_or(0.0, |t| f64::from(t.delta_secs()));

    let server_ptr: *const AssetServer = match world.get_resource::<AssetServer>() {
        Some(server) => server,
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
        .map(|s| s as *const _);
    #[cfg(feature = "audio")]
    let audio_clock_ptr: Option<*const acacia_audio::AudioClock> = world
        .get_resource::<acacia_audio::AudioClock>()
        .map(|c| c as *const _);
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

    for (&entity, canvas) in store.iter_mut() {
        for i in 0..canvas.dom.nodes.len() {
            if canvas.dom.nodes[i].tag != VIDEO_TAG {
                continue;
            }
            let id: SurfaceId = (entity, i as u32);
            scratch.seen_surfaces.insert(id);

            let attrs = &canvas.dom.nodes[i].attributes;
            let src = attr(attrs, "src").unwrap_or("").to_string();
            let looping = attr(attrs, "loop") == Some("true");
            let autoplay = attr(attrs, "autoplay") == Some("true");
            let speed = attr(attrs, "playback-speed")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(1.0);
            let playing_attr = attr(attrs, "data-playing").map(str::to_owned);

            if src.is_empty() {
                continue;
            }

            // (Re)create the playback when missing or when `src` changed.
            let needs_load = state.playbacks.get(&id).is_none_or(|pb| pb.src != src);
            if needs_load {
                // A changed (or first-seen) src invalidates any existing stream
                // for this surface; drop it so the compressed path below rebuilds
                // a fresh decoder for the new clip.
                streams.map.remove(&id);
                match load_clip(server, &src) {
                    Ok(handle) => {
                        let mut pb = VideoPlayback::new(handle, src.clone());
                        if autoplay {
                            pb.state = PlaybackState::Playing;
                            state.events.push(VideoEvent {
                                entity,
                                dom_index: i as u32,
                                kind: VideoEventKind::Started,
                            });
                        }
                        state.playbacks.insert(id, pb);
                        set_background_sentinel(&mut canvas.dom, i, surface_key(id));
                    }
                    Err(message) => {
                        state.events.push(VideoEvent {
                            entity,
                            dom_index: i as u32,
                            kind: VideoEventKind::Error(message),
                        });
                        state.playbacks.remove(&id);
                        continue;
                    }
                }
            }

            let Some(pb) = state.playbacks.get_mut(&id) else {
                continue;
            };
            pb.looping = looping;
            pb.speed = speed;
            apply_play_state(
                pb,
                playing_attr.as_deref(),
                entity,
                i as u32,
                &mut state.events,
            );

            if let Some(clip) = pb.clip.get() {
                // One-shot seek request: apply, then clear the attribute. A
                // seek also restarts the audio voice so the sound jumps to the
                // new position rather than continuing from its old one.
                if let Some(seek_str) = take_node_attr(&mut canvas.dom.nodes[i], "data-seek") {
                    if let Ok(secs) = seek_str.parse::<f64>() {
                        pb.seek(secs, &clip);
                        #[cfg(feature = "audio")]
                        crate::audio_route::reset_audio_after_seek(pb, audio_state);
                    }
                    canvas.dom.mark_dirty(i as u32, DirtyFlags::PAINT_DIRTY);
                }

                // When the clip has an audio track and the audio engine is
                // present, route the PCM and let the audio sample clock be the
                // sync master; otherwise advance on the frame dt.
                #[cfg(feature = "audio")]
                let master_seconds = crate::audio_route::route_audio_and_master(
                    pb,
                    &clip,
                    surface_key(id),
                    audio_state,
                    audio_clock,
                );
                #[cfg(not(feature = "audio"))]
                let master_seconds: Option<f64> = None;

                for kind in pb.advance_synced(master_seconds, dt, &clip) {
                    state.events.push(VideoEvent {
                        entity,
                        dom_index: i as u32,
                        kind,
                    });
                }

                // A compressed clip streams on demand: advance its decoder to the
                // playback clock here (LateUpdate) so the PreRender bind path only
                // uploads the already-decoded current frame. Eager clips index
                // their in-RAM frames and keep no stream.
                if clip.frames().is_none() {
                    let stream = match streams.map.entry(id) {
                        Entry::Occupied(e) => Some(e.into_mut()),
                        Entry::Vacant(v) => StreamState::for_clip(&clip).map(|s| v.insert(s)),
                    };
                    if let Some(stream) = stream {
                        stream.frame_at(pb.clock);
                    }
                }

                // Publish read-only status back to the DOM so the managed UI
                // Video control can read it.
                let node = &mut canvas.dom.nodes[i];
                set_node_attr(node, "data-position", format!("{:.6}", pb.clock));
                set_node_attr(node, "data-duration", format!("{:.6}", clip.duration));
                set_node_attr(node, "data-state", state_str(pb.state).to_string());
            }
        }
    }

    // Drop playbacks (and their streams) whose `<video>` node disappeared.
    state
        .playbacks
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    streams.sweep(&scratch.seen_surfaces);
    scratch.seen_surfaces.clear();
    world.insert_resource(scratch);
}

/// Apply the `data-playing` attribute to the transport state, emitting a
/// `Started` event on a stopped -> playing transition.
fn apply_play_state(
    pb: &mut VideoPlayback,
    playing_attr: Option<&str>,
    entity: acacia_core::Entity,
    dom_index: u32,
    events: &mut Vec<VideoEvent>,
) {
    match playing_attr {
        Some("true") => {
            if pb.state != PlaybackState::Playing {
                let was_stopped = pb.state == PlaybackState::Stopped;
                pb.state = PlaybackState::Playing;
                if was_stopped {
                    events.push(VideoEvent {
                        entity,
                        dom_index,
                        kind: VideoEventKind::Started,
                    });
                }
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
            pb.current_index = 0;
        }
        _ => {}
    }
}

/// Set the node's inline `background-image` to the keyed sentinel (so the
/// painter emits its quad bound to this surface's texture) and mark it dirty so
/// the style cascade picks it up.
fn set_background_sentinel(dom: &mut DomTree, index: usize, key: u32) {
    let attr_key = "style:background-image".to_string();
    let sentinel = video_sentinel(key);
    let node = &mut dom.nodes[index];
    if node
        .attributes
        .iter()
        .any(|(k, v)| *k == attr_key && *v == sentinel)
    {
        return;
    }
    if let Some(existing) = node.attributes.iter_mut().find(|(k, _)| *k == attr_key) {
        existing.1 = sentinel;
    } else {
        node.attributes.push((attr_key, sentinel));
    }
    dom.mark_dirty(
        index as u32,
        DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
    );
}

/// PreRender: upload every active playback's current frame into its own UI
/// image texture slot, and release textures for surfaces that disappeared.
pub fn video_ui_bind_system(world: &mut World) {
    let state_ptr: *const VideoState = match world.get_resource::<VideoState>() {
        Some(state) => state,
        None => return,
    };
    let streams_ptr: *const UiVideoStreams = match world.get_resource::<UiVideoStreams>() {
        Some(streams) => streams,
        None => return,
    };
    let gpu_ptr: *const GpuDevice = match world.get_resource::<GpuDevice>() {
        Some(gpu) => gpu,
        None => return,
    };
    let pipeline_ptr: *const UiPipelineRes = match world.get_resource::<UiPipelineRes>() {
        Some(pipeline) => pipeline,
        None => return,
    };
    let mut scratch = world
        .remove_resource::<VideoUiScratch>()
        .unwrap_or_default();
    scratch.live_surface_keys.clear();
    let Some(buffers) = world.get_resource_mut::<UiGpuBuffers>() else {
        world.insert_resource(scratch);
        return;
    };

    // SAFETY: VideoState, UiVideoStreams, GpuDevice, UiPipelineRes and
    // UiGpuBuffers are distinct resources; only UiGpuBuffers is mutated.
    let state = unsafe { &*state_ptr };
    let streams = unsafe { &*streams_ptr };
    let gpu = unsafe { &*gpu_ptr };
    let pipeline_res = unsafe { &*pipeline_ptr };

    for (&id, pb) in &state.playbacks {
        let Some(clip) = pb.clip.get() else {
            continue;
        };
        // Eager clips index their in-RAM frames; a compressed clip's current
        // frame was decoded to the clock in `ui_video_system` and held in the
        // per-surface stream state.
        let frame = match clip.frames() {
            Some(frames) => frames.get(pb.current_index),
            None => streams.current_for(id),
        };
        let Some(frame) = frame else {
            continue;
        };
        let key = surface_key(id);
        scratch.live_surface_keys.insert(key);
        if let Err(error) = buffers.upload_surface_rgba(
            gpu,
            pipeline_res,
            UiSurfaceRgbaUpload {
                key,
                width: frame.width,
                height: frame.height,
                rgba: &frame.rgba,
            },
        ) {
            tracing::warn!(%error, "failed to upload video UI surface");
        }
    }
    buffers.clear_unused_surfaces(&scratch.live_surface_keys);
    scratch.live_surface_keys.clear();
    world.insert_resource(scratch);
}

#[cfg(test)]
mod tests;
