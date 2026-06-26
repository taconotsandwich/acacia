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

use std::collections::HashSet;

use acacia_app::Time;
use acacia_core::AssetId;
use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_ui::{DomNode, DomTree, UiDocumentStore};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes};
use uuid::Uuid;

use crate::clip::VideoClip;
use crate::events::{VideoEvent, VideoEventKind};
use crate::instance::{PlaybackState, SurfaceId, VideoPlayback, VideoState};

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

    // SAFETY: AssetServer, VideoState, UiDocumentStore, AudioState and
    // AudioClock are distinct resources occupying separate slots; we never
    // borrow the same one twice, and only VideoState is mutated through its pointer.
    let server = unsafe { &*server_ptr };
    let state = unsafe { &mut *state_ptr };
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
            let needs_load = state.playbacks.get(&id).map_or(true, |pb| pb.src != src);
            if needs_load {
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

                // Publish read-only status back to the DOM so the managed UI
                // Video control can read it.
                let node = &mut canvas.dom.nodes[i];
                set_node_attr(node, "data-position", format!("{:.6}", pb.clock));
                set_node_attr(node, "data-duration", format!("{:.6}", clip.duration));
                set_node_attr(node, "data-state", state_str(pb.state).to_string());
            }
        }
    }

    // Drop playbacks whose `<video>` node disappeared.
    state
        .playbacks
        .retain(|id, _| scratch.seen_surfaces.contains(id));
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

    // SAFETY: VideoState, GpuDevice, UiPipelineRes and UiGpuBuffers are
    // distinct resources; only UiGpuBuffers is mutated.
    let state = unsafe { &*state_ptr };
    let gpu = unsafe { &*gpu_ptr };
    let pipeline_res = unsafe { &*pipeline_ptr };

    for (&id, pb) in &state.playbacks {
        let Some(clip) = pb.clip.get() else {
            continue;
        };
        let Some(frame) = clip.frames.get(pb.current_index) else {
            continue;
        };
        let key = surface_key(id);
        scratch.live_surface_keys.insert(key);
        buffers.upload_surface_rgba(
            gpu.device(),
            gpu.queue(),
            pipeline_res,
            key,
            frame.width,
            frame.height,
            &frame.rgba,
        );
    }
    buffers.clear_unused_surfaces(&scratch.live_surface_keys);
    scratch.live_surface_keys.clear();
    world.insert_resource(scratch);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::VideoClipLoader;
    use acacia_ecs::World;
    use acacia_ui::systems::build_canvas_state_from_doc;
    use acacia_ui::{parse_ui_document, RenderMode};
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    fn write_temp_gif(tag: &str, frames: &[[u8; 3]]) -> std::path::PathBuf {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for rgb in frames {
                let image = RgbaImage::from_pixel(8, 8, Rgba([rgb[0], rgb[1], rgb[2], 255]));
                encoder
                    .encode_frame(Frame::from_parts(
                        image,
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        // Unique per test (tests run on multiple threads in one process).
        let path = std::env::temp_dir().join(format!(
            "acacia_video_uitest_{}_{tag}.gif",
            std::process::id()
        ));
        std::fs::write(&path, &bytes).unwrap();
        path
    }

    fn world_with_video(markup: &str) -> (World, acacia_core::Entity) {
        let mut world = World::new();
        world.insert_resource(VideoState::new());
        let mut server = AssetServer::new();
        server.register_loader(VideoClipLoader);
        world.insert_resource(server);
        world.insert_resource(UiDocumentStore::new());

        let doc = parse_ui_document(markup);
        let canvas = build_canvas_state_from_doc(
            &doc,
            None,
            RenderMode::ScreenSpaceOverlay,
            acacia_ui::CanvasScaleMode::ConstantPixelSize,
            acacia_window::WindowId::PRIMARY,
            0,
            None,
            None,
            [960.0, 540.0],
            acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            1.0,
            [0.0, 0.0],
            false,
            false,
        );
        let entity = world.spawn();
        world
            .get_resource_mut::<UiDocumentStore>()
            .unwrap()
            .insert(entity, canvas);
        (world, entity)
    }

    #[test]
    fn ui_video_system_reuses_seen_surface_scratch_for_cleanup() {
        let gif = write_temp_gif("scratch", &[[255, 0, 0], [0, 255, 0]]);
        let src = gif.to_string_lossy().to_string();
        let markup =
            format!("<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\" /></Panel>");
        let (mut world, entity) = world_with_video(&markup);
        let mut scratch = VideoUiScratch::new();
        scratch.seen_surfaces.reserve(16);
        let seen_capacity = scratch.seen_surfaces.capacity();
        world.insert_resource(scratch);

        ui_video_system(&mut world);
        assert_eq!(
            world.get_resource::<VideoState>().unwrap().playbacks.len(),
            1
        );
        {
            let scratch = world.get_resource::<VideoUiScratch>().unwrap();
            assert!(scratch.seen_surfaces.is_empty());
            assert_eq!(scratch.seen_surfaces.capacity(), seen_capacity);
        }

        {
            let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
            let canvas = store.get_mut(entity).unwrap();
            for node in &mut canvas.dom.nodes {
                if node.tag == VIDEO_TAG {
                    node.tag = "panel".to_string();
                }
            }
        }
        ui_video_system(&mut world);

        assert!(
            world
                .get_resource::<VideoState>()
                .unwrap()
                .playbacks
                .is_empty(),
            "playback should be removed when the Video node disappears"
        );
        let scratch = world.get_resource::<VideoUiScratch>().unwrap();
        assert!(scratch.seen_surfaces.is_empty());
        assert_eq!(scratch.seen_surfaces.capacity(), seen_capacity);

        let _ = std::fs::remove_file(&gif);
    }

    #[test]
    fn ui_video_system_creates_playback_and_marks_node() {
        let gif = write_temp_gif("create", &[[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        let src = gif.to_string_lossy().to_string();
        let markup =
            format!("<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\" /></Panel>");
        let (mut world, entity) = world_with_video(&markup);

        ui_video_system(&mut world);

        let state = world.get_resource::<VideoState>().unwrap();
        assert_eq!(state.playbacks.len(), 1, "one <video> node -> one playback");

        let pb = state.playbacks.values().next().unwrap();
        assert_eq!(pb.state, PlaybackState::Playing, "autoplay starts playback");
        let clip = pb.clip.get().expect("clip decoded synchronously");
        assert_eq!(clip.frames.len(), 3);
        assert_eq!((clip.width, clip.height), (8, 8));

        // The painter only emits a quad when background-image is set.
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let node = store
            .get(entity)
            .unwrap()
            .dom
            .nodes
            .iter()
            .find(|n| n.tag == VIDEO_TAG)
            .unwrap();
        assert!(node
            .attributes
            .iter()
            .any(|(k, v)| k == "style:background-image" && !v.is_empty()));

        let _ = std::fs::remove_file(&gif);
    }

    #[test]
    fn ui_video_system_supports_multiple_videos() {
        let gif_a = write_temp_gif("multi_a", &[[255, 0, 0], [0, 255, 0]]);
        let gif_b = write_temp_gif("multi_b", &[[0, 0, 255], [255, 255, 0]]);
        let markup = format!(
            "<Panel name=\"root\"><Video name=\"a\" src=\"{}\" autoplay=\"true\" /><Video name=\"b\" src=\"{}\" autoplay=\"true\" /></Panel>",
            gif_a.to_string_lossy(),
            gif_b.to_string_lossy()
        );
        let (mut world, entity) = world_with_video(&markup);

        ui_video_system(&mut world);

        let state = world.get_resource::<VideoState>().unwrap();
        assert_eq!(
            state.playbacks.len(),
            2,
            "two <video> nodes -> two playbacks"
        );

        // Distinct surfaces map to distinct, non-zero texture keys.
        let keys: HashSet<u32> = state.playbacks.keys().map(|&id| surface_key(id)).collect();
        assert_eq!(keys.len(), 2, "each surface gets a distinct texture key");
        assert!(
            keys.iter().all(|&k| k != 0),
            "video keys never collide with key 0"
        );

        // Each <video> node carries its own keyed background-image sentinel.
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let sentinels: HashSet<String> = store
            .get(entity)
            .unwrap()
            .dom
            .nodes
            .iter()
            .filter(|n| n.tag == VIDEO_TAG)
            .filter_map(|n| {
                n.attributes
                    .iter()
                    .find(|(k, _)| k == "style:background-image")
                    .map(|(_, v)| v.clone())
            })
            .collect();
        assert_eq!(sentinels.len(), 2, "distinct keyed sentinels");
        assert!(sentinels.iter().all(|s| s.starts_with("url(\"video:")));

        let _ = std::fs::remove_file(&gif_a);
        let _ = std::fs::remove_file(&gif_b);
    }

    #[test]
    fn ui_video_system_seek_repositions_and_publishes_status() {
        let gif = write_temp_gif("seek", &[[255, 0, 0], [0, 255, 0], [0, 0, 255]]); // 0.3s
        let src = gif.to_string_lossy().to_string();
        let markup =
            format!("<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\" /></Panel>");
        let (mut world, entity) = world_with_video(&markup);

        ui_video_system(&mut world);

        // Status attributes are published after a tick.
        {
            let store = world.get_resource::<UiDocumentStore>().unwrap();
            let node = store
                .get(entity)
                .unwrap()
                .dom
                .nodes
                .iter()
                .find(|n| n.tag == VIDEO_TAG)
                .unwrap();
            assert!(node.attributes.iter().any(|(k, _)| k == "data-duration"));
            assert_eq!(
                node.attributes
                    .iter()
                    .find(|(k, _)| k == "data-state")
                    .map(|(_, v)| v.as_str()),
                Some("playing")
            );
        }

        // Request a seek to 0.15s (-> frame 1) via the attribute.
        {
            let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
            let canvas = store.get_mut(entity).unwrap();
            let idx = canvas
                .dom
                .nodes
                .iter()
                .position(|n| n.tag == VIDEO_TAG)
                .unwrap();
            canvas.dom.nodes[idx]
                .attributes
                .push(("data-seek".to_string(), "0.15".to_string()));
        }

        ui_video_system(&mut world);

        let state = world.get_resource::<VideoState>().unwrap();
        let pb = state.playbacks.values().next().unwrap();
        assert_eq!(pb.current_index, 1, "seek to 0.15s selects frame 1");

        // The one-shot data-seek attribute was consumed.
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let node = store
            .get(entity)
            .unwrap()
            .dom
            .nodes
            .iter()
            .find(|n| n.tag == VIDEO_TAG)
            .unwrap();
        assert!(!node.attributes.iter().any(|(k, _)| k == "data-seek"));

        let _ = std::fs::remove_file(&gif);
    }

    #[test]
    fn ui_video_system_reports_error_for_missing_src() {
        let markup =
            "<Panel name=\"root\"><Video name=\"screen\" src=\"/no/such/file.gif\" autoplay=\"true\" /></Panel>";
        let (mut world, _entity) = world_with_video(markup);

        ui_video_system(&mut world);

        let state = world.get_resource::<VideoState>().unwrap();
        assert!(
            state.playbacks.is_empty(),
            "failed load creates no playback"
        );
        assert!(
            state
                .events
                .iter()
                .any(|e| matches!(e.kind, VideoEventKind::Error(_))),
            "an error event is recorded"
        );
    }

    /// End-to-end A/V sync: an AVI with an audio track plays through the audio
    /// engine and its video frame is driven by the (manually-advanced) DSP
    /// sample clock, not the frame dt.
    #[cfg(feature = "audio")]
    #[test]
    fn ui_video_system_syncs_video_to_audio_clock() {
        use acacia_app::App;
        use acacia_audio::{AudioClock, AudioPlugin};
        use acacia_loader::AssetLoaderPlugin;

        // 4-frame, 0.4s MJPEG AVI with a short silent PCM track at 48 kHz.
        let pcm = vec![0i16; 4800];
        let avi = crate::decode::avi::tests::make_mjpeg_avi(
            &[[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]],
            8,
            8,
            100_000,
            Some((&pcm, 48_000, 1)),
        );
        let path =
            std::env::temp_dir().join(format!("acacia_video_synctest_{}.avi", std::process::id()));
        std::fs::write(&path, &avi).unwrap();
        let src = path.to_string_lossy().to_string();

        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        app.add_plugin(crate::VideoPlugin);
        app.world.insert_resource(UiDocumentStore::new());

        let markup = format!(
            "<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\"/></Panel>"
        );
        let doc = acacia_ui::parse_ui_document(&markup);
        let canvas = acacia_ui::systems::build_canvas_state_from_doc(
            &doc,
            None,
            acacia_ui::RenderMode::ScreenSpaceOverlay,
            acacia_ui::CanvasScaleMode::ConstantPixelSize,
            acacia_window::WindowId::PRIMARY,
            0,
            None,
            None,
            [960.0, 540.0],
            acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            1.0,
            [0.0, 0.0],
            false,
            false,
        );
        let entity = app.world.spawn();
        app.world
            .get_resource_mut::<UiDocumentStore>()
            .unwrap()
            .insert(entity, canvas);

        // First tick: create the playback, route audio, record the start sample.
        ui_video_system(&mut app.world);
        {
            let state = app.world.get_resource::<VideoState>().unwrap();
            let pb = state.playbacks.values().next().unwrap();
            assert_eq!(pb.current_index, 0);
            assert!(pb.audio_voice.is_some(), "audio routed to the mixer");
        }

        // Advance the master audio clock by 0.25s; the video frame must follow.
        app.world
            .get_resource::<AudioClock>()
            .unwrap()
            .0
            .advance(12_000); // 0.25s at 48 kHz
        ui_video_system(&mut app.world);
        {
            let state = app.world.get_resource::<VideoState>().unwrap();
            let pb = state.playbacks.values().next().unwrap();
            assert_eq!(
                pb.current_index, 2,
                "0.25s on the audio clock -> frame 2, regardless of frame dt"
            );
        }

        let _ = std::fs::remove_file(&path);
    }

    /// Regression test: seeking while audio is playing must jump the video to
    /// the seek position (restarting the audio voice there) rather than snapping
    /// back to the elapsed-audio position.
    #[cfg(feature = "audio")]
    #[test]
    fn ui_video_system_seek_with_audio_restarts_at_new_position() {
        use acacia_app::App;
        use acacia_audio::{AudioClock, AudioPlugin};
        use acacia_loader::AssetLoaderPlugin;

        let pcm = vec![0i16; 4800];
        let avi = crate::decode::avi::tests::make_mjpeg_avi(
            &[[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]],
            8,
            8,
            100_000,
            Some((&pcm, 48_000, 1)),
        );
        let path =
            std::env::temp_dir().join(format!("acacia_video_seekaudio_{}.avi", std::process::id()));
        std::fs::write(&path, &avi).unwrap();
        let src = path.to_string_lossy().to_string();

        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        app.add_plugin(crate::VideoPlugin);
        app.world.insert_resource(UiDocumentStore::new());

        let markup = format!(
            "<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\"/></Panel>"
        );
        let doc = acacia_ui::parse_ui_document(&markup);
        let canvas = acacia_ui::systems::build_canvas_state_from_doc(
            &doc,
            None,
            acacia_ui::RenderMode::ScreenSpaceOverlay,
            acacia_ui::CanvasScaleMode::ConstantPixelSize,
            acacia_window::WindowId::PRIMARY,
            0,
            None,
            None,
            [960.0, 540.0],
            acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
            1.0,
            [0.0, 0.0],
            false,
            false,
        );
        let entity = app.world.spawn();
        app.world
            .get_resource_mut::<UiDocumentStore>()
            .unwrap()
            .insert(entity, canvas);

        ui_video_system(&mut app.world); // start, audio routed at t=0
        app.world
            .get_resource::<AudioClock>()
            .unwrap()
            .0
            .advance(12_000); // 0.25s
        ui_video_system(&mut app.world);
        assert_eq!(
            app.world
                .get_resource::<VideoState>()
                .unwrap()
                .playbacks
                .values()
                .next()
                .unwrap()
                .current_index,
            2
        );

        // Seek back to 0.05s (frame 0) while audio is playing.
        {
            let store = app.world.get_resource_mut::<UiDocumentStore>().unwrap();
            let canvas = store.get_mut(entity).unwrap();
            let idx = canvas
                .dom
                .nodes
                .iter()
                .position(|n| n.tag == VIDEO_TAG)
                .unwrap();
            canvas.dom.nodes[idx]
                .attributes
                .push(("data-seek".to_string(), "0.05".to_string()));
        }
        ui_video_system(&mut app.world);

        let state = app.world.get_resource::<VideoState>().unwrap();
        let pb = state.playbacks.values().next().unwrap();
        assert_eq!(
            pb.current_index, 0,
            "after seek the frame follows the seek position, not elapsed audio"
        );
        assert!(
            pb.audio_voice.is_some(),
            "the audio voice is restarted at the seek position"
        );

        let _ = std::fs::remove_file(&path);
    }
}
