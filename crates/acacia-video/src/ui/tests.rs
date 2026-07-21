use super::*;
use crate::clip::VideoClipLoader;
use acacia_ecs::World;
use acacia_ui::systems::{build_canvas_state_from_doc, UICanvasBuildConfig};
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
    world.insert_resource(UiVideoStreams::new());
    let mut server = AssetServer::new();
    server.register_loader(VideoClipLoader);
    world.insert_resource(server);
    world.insert_resource(UiDocumentStore::new());

    let doc = parse_ui_document(markup);
    let canvas = build_canvas_state_from_doc(
        &doc,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::WindowId::PRIMARY,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [0.0, 0.0],
            depth_test: false,
            face_camera: false,
        },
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
    let markup = format!(
        "<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\" /></Panel>"
    );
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
    let markup = format!(
        "<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\" /></Panel>"
    );
    let (mut world, entity) = world_with_video(&markup);

    ui_video_system(&mut world);

    let state = world.get_resource::<VideoState>().unwrap();
    assert_eq!(state.playbacks.len(), 1, "one <video> node -> one playback");

    let pb = state.playbacks.values().next().unwrap();
    assert_eq!(pb.state, PlaybackState::Playing, "autoplay starts playback");
    let clip = pb.clip.get().expect("clip decoded synchronously");
    assert_eq!(clip.frame_count, 3);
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
    let markup = format!(
        "<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\" /></Panel>"
    );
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
        UICanvasBuildConfig {
            mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::WindowId::PRIMARY,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [0.0, 0.0],
            depth_test: false,
            face_camera: false,
        },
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
        UICanvasBuildConfig {
            mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::WindowId::PRIMARY,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [0.0, 0.0],
            depth_test: false,
            face_camera: false,
        },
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

/// A compressed (WebM/AV1) `<video>` streams on demand: `ui_video_system`
/// (LateUpdate) opens one decoder per surface and advances its current frame to
/// the playback clock, so the PreRender bind path has a ready frame to upload
/// without decoding. Exercises the real ffmpeg backend.
#[cfg(feature = "codec-ffmpeg")]
#[test]
fn ui_video_system_streams_compressed_clip() {
    const WEBM: &[u8] = include_bytes!("../decode/fixtures/tiny_av1_opus.webm");
    let path =
        std::env::temp_dir().join(format!("acacia_video_uistream_{}.webm", std::process::id()));
    std::fs::write(&path, WEBM).unwrap();
    let src = path.to_string_lossy().to_string();
    let markup = format!(
        "<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" autoplay=\"true\" /></Panel>"
    );
    let (mut world, _entity) = world_with_video(&markup);

    ui_video_system(&mut world);

    // The compressed clip loaded and produced exactly one playback.
    let id: SurfaceId = {
        let state = world.get_resource::<VideoState>().unwrap();
        assert_eq!(state.playbacks.len(), 1, "one <video> -> one playback");
        let pb = state.playbacks.values().next().unwrap();
        assert!(
            pb.clip.get().unwrap().frames().is_none(),
            "webm loads as a compressed (streamed) source"
        );
        *state.playbacks.keys().next().unwrap()
    };

    // A streaming decoder was opened for the surface and holds the first frame,
    // advanced to the clock by the LateUpdate system.
    let streams = world.get_resource::<UiVideoStreams>().unwrap();
    assert_eq!(
        streams.len(),
        1,
        "one compressed surface -> one open stream"
    );
    let frame = streams
        .current_for(id)
        .expect("the stream holds a decoded frame");
    assert_eq!((frame.width, frame.height), (64, 64));
    assert_eq!(frame.rgba.len(), 64 * 64 * 4, "tightly packed RGBA8");

    let _ = std::fs::remove_file(&path);
}
