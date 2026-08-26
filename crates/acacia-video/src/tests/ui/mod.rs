use super::*;
use crate::clip::VideoClipLoader;
use acacia_ecs::World;
use acacia_loader::{MemoryProvider, TomlCatalog};
use acacia_ui::systems::{build_canvas_state_from_doc, UICanvasBuildConfig};
use acacia_ui::{parse_ui_document, RenderMode};

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/tiny_av1_opus.webm");

fn write_temp_video(tag: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "acacia-video-ui-{tag}-{}.webm",
        acacia_core::AssetId::new()
    ));
    std::fs::write(&path, WEBM).expect("write video fixture");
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

    let entity = world.spawn();
    let canvas = build_canvas(markup);
    world
        .get_resource_mut::<UiDocumentStore>()
        .expect("document store")
        .insert(entity, canvas);
    (world, entity)
}

/// Swap the canvas under an entity, the way a hot reload does.
fn reload_document(world: &mut World, entity: acacia_core::Entity, markup: &str) {
    let canvas = build_canvas(markup);
    world
        .get_resource_mut::<UiDocumentStore>()
        .expect("document store")
        .insert(entity, canvas);
}

fn build_canvas(markup: &str) -> acacia_ui::UICanvasState {
    let doc = parse_ui_document(markup);
    build_canvas_state_from_doc(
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
    )
}

fn update_until(world: &mut World, condition: impl Fn(&World) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        world.resource::<AssetServer>().process_dependencies();
        ui_video_system(world);
        if condition(world) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "video update timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn install_catalog_video(
    world: &mut World,
    key: &str,
    asset_id: acacia_core::AssetId,
    bytes: &[u8],
) {
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = 1

[[groups]]
id = 1
file = "video.bin"
compression = "none"

[[entries]]
asset_id = "{asset_id}"
type_name = "acacia.video.videoclip"
content_group = 1
offset = 0
compressed_size = {size}
uncompressed_size = {size}
keys = ["{key}"]
"#,
        size = bytes.len()
    ))
    .expect("video catalog");
    let mut provider = MemoryProvider::new();
    provider.insert(asset_id, bytes.to_vec());
    let server = world.resource_mut::<AssetServer>();
    server.add_catalog(catalog);
    server.add_provider(provider);
}

#[test]
fn creates_streaming_playback_and_marks_node() {
    let key = "project://assets/videos/intro.webm";
    let asset_id = acacia_core::AssetId::new();
    let markup = format!(
        "<Panel name=\"root\"><Video name=\"screen\" src=\"{key}\" autoplay=\"true\" /></Panel>"
    );
    let (mut world, entity) = world_with_video(&markup);
    install_catalog_video(&mut world, key, asset_id, WEBM);

    update_until(&mut world, |world| {
        let streams = world.resource::<UiVideoStreams>();
        streams
            .map
            .keys()
            .next()
            .is_some_and(|id| streams.current_for(id).is_some())
    });

    let (id, handle) = {
        let state = world.resource::<VideoState>();
        let (id, playback) = state.playbacks.iter().next().expect("playback");
        let id = id.clone();
        assert_eq!(playback.clip.id(), asset_id);
        assert_eq!(playback.state, PlaybackState::Playing);
        let clip = playback.clip.get().expect("clip loaded");
        assert_eq!((clip.width, clip.height), (64, 64));
        assert_eq!(clip.codec, "av1");
        assert_eq!(
            state
                .events
                .iter()
                .filter(|event| matches!(event.kind, VideoEventKind::Started))
                .count(),
            1
        );
        (id, playback.clip.clone())
    };
    assert!(world.resource::<UiVideoStreams>().current_for(&id).is_some());

    let store = world.resource::<UiDocumentStore>();
    let node = store
        .get(entity)
        .expect("canvas")
        .dom
        .nodes
        .iter()
        .find(|node| node.tag == VIDEO_TAG)
        .expect("video node");
    assert!(node
        .attributes
        .iter()
        .any(|(key, value)| key == "style:background-image" && value.starts_with("url(\"video:")));
    drop(store);

    assert!(handle.reload_with(VideoClip::from_bytes(WEBM).expect("replacement clip")));
    let replacement = handle.get().expect("replacement loaded");
    update_until(&mut world, |world| {
        let streams = world.resource::<UiVideoStreams>();
        streams
            .map
            .get(&id)
            .is_some_and(|stream| stream.matches_clip(&replacement) && stream.current().is_some())
    });
    assert!(world
        .resource::<UiVideoStreams>()
        .map
        .get(&id)
        .expect("replacement stream")
        .matches_clip(&replacement));

    drop(replacement);
    drop(handle);
    {
        let node = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas")
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        node.attributes
            .iter_mut()
            .find(|(key, _)| key == "src")
            .expect("src")
            .1
            .clear();
    }
    ui_video_system(&mut world);
    assert!(world
        .resource::<AssetServer>()
        .get_handle::<VideoClip>(asset_id)
        .is_some());
}

#[test]
fn supports_multiple_video_surfaces() {
    let first = write_temp_video("multiple-first");
    let second = write_temp_video("multiple-second");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        first.to_string_lossy(),
        second.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);

    ui_video_system(&mut world);

    let state = world.resource::<VideoState>();
    assert_eq!(state.playbacks.len(), 2);
    assert_eq!(world.resource::<UiVideoStreams>().len(), 2);
    let ids: Vec<_> = state.playbacks.keys().cloned().collect();
    let scratch = world.resource::<VideoUiScratch>();
    let keys: HashSet<_> = ids.iter().map(|id| scratch.surface_keys[id]).collect();
    assert_eq!(keys.len(), 2);
    let asset_ids: HashSet<_> = state
        .playbacks
        .values()
        .map(|playback| playback.clip.id())
        .collect();
    assert_eq!(
        asset_ids.len(),
        1,
        "identical content shares one clip asset"
    );

    std::fs::remove_file(first).ok();
    std::fs::remove_file(second).ok();
}

#[test]
fn seek_repositions_stream_and_publishes_status() {
    let video = write_temp_video("seek");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .playbacks
            .keys()
            .next()
            .is_some_and(|id| {
                world
                    .resource::<UiVideoStreams>()
                    .current_for(id)
                    .is_some()
            })
    });

    let duration = world
        .resource::<VideoState>()
        .playbacks
        .values()
        .next()
        .expect("playback")
        .clip
        .get()
        .expect("clip")
        .duration;
    let target = duration * 0.5;
    {
        let canvas = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas");
        let node = canvas
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        node.attributes
            .push(("data-seek".to_string(), target.to_string()));
    }

    update_until(&mut world, |world| {
        let state = world.resource::<VideoState>();
        let Some(id) = state.playbacks.keys().next() else {
            return false;
        };
        world
            .resource::<UiVideoStreams>()
            .current_for(id)
            .is_some_and(|frame| frame.pts <= target + 1e-6)
    });

    let state = world.resource::<VideoState>();
    let (id, playback) = state.playbacks.iter().next().expect("playback");
    assert!((playback.clock - target).abs() < 1e-6);
    let streams = world.resource::<UiVideoStreams>();
    let frame = streams.current_for(id).expect("frame after seek");
    assert!(frame.pts <= target + 1e-6);

    let store = world.resource::<UiDocumentStore>();
    let node = store
        .get(entity)
        .expect("canvas")
        .dom
        .nodes
        .iter()
        .find(|node| node.tag == VIDEO_TAG)
        .expect("video node");
    assert!(!node.attributes.iter().any(|(key, _)| key == "data-seek"));
    assert!(node
        .attributes
        .iter()
        .any(|(key, _)| key == "data-duration"));

    std::fs::remove_file(video).ok();
}

#[test]
fn playing_again_after_end_restarts_from_zero() {
    let video = write_temp_video("restart-ended");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);

    {
        let playback = world
            .resource_mut::<VideoState>()
            .playbacks
            .values_mut()
            .next()
            .expect("playback");
        let duration = playback.clip.get().expect("clip").duration;
        playback.clock = duration;
        playback.state = PlaybackState::Stopped;
        playback.started_emitted = false;
    }
    {
        let node = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas")
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        set_node_attr(node, "data-playing", "true".to_string());
    }

    ui_video_system(&mut world);
    let state = world.resource::<VideoState>();
    let playback = state.playbacks.values().next().expect("playback");
    assert_eq!(playback.state, PlaybackState::Playing);
    assert_eq!(playback.clock, 0.0);

    std::fs::remove_file(video).ok();
}

#[test]
fn missing_source_reports_error() {
    let video = std::env::temp_dir().join(format!(
        "acacia-video-ui-missing-{}.webm",
        acacia_core::AssetId::new()
    ));
    std::fs::remove_file(&video).ok();
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);
    ui_video_system(&mut world);

    let state = world.resource::<VideoState>();
    assert!(state.playbacks.is_empty());
    let error_count = state
        .events
        .iter()
        .filter(|event| matches!(event.kind, VideoEventKind::Error(_)))
        .count();
    assert_eq!(error_count, 1);
    drop(state);

    ui_video_system(&mut world);
    let repeated_count = {
        let state = world.resource::<VideoState>();
        state
            .events
            .iter()
            .filter(|event| matches!(event.kind, VideoEventKind::Error(_)))
            .count()
    };
    assert_eq!(repeated_count, 1, "unchanged failed sources stay latched");

    std::fs::write(&video, WEBM).expect("create previously missing source");
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .events
            .iter()
            .any(|event| matches!(event.kind, VideoEventKind::Started))
    });
    let state = world.resource::<VideoState>();
    assert_eq!(state.playbacks.len(), 1);
    assert_eq!(
        state.playbacks.values().next().expect("playback").state,
        PlaybackState::Playing
    );
    assert_eq!(
        state
            .events
            .iter()
            .filter(|event| matches!(event.kind, VideoEventKind::Started))
            .count(),
        1,
        "failed autoplay does not start before a frame exists"
    );
    std::fs::remove_file(video).ok();
}

#[test]
fn disappearing_or_empty_node_releases_stream() {
    let video = write_temp_video("cleanup");
    let markup = format!(
        "<Panel><Video src=\"{}\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    {
        let node = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas")
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        node.attributes.push((
            "style:background-image".to_string(),
            "url(\"poster.png\")".to_string(),
        ));
    }
    ui_video_system(&mut world);
    assert_eq!(world.resource::<UiVideoStreams>().len(), 1);
    let asset_id = world
        .resource::<VideoState>()
        .playbacks
        .values()
        .next()
        .expect("playback")
        .clip
        .id();

    {
        let node = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas")
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        set_node_attr(
            node,
            "style:background-image",
            "url(\"replacement.png\")".to_string(),
        );
    }
    ui_video_system(&mut world);

    {
        let canvas = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas");
        let node = canvas
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        node.attributes
            .iter_mut()
            .find(|(key, _)| key == "src")
            .expect("src")
            .1
            .clear();
    }
    ui_video_system(&mut world);
    assert!(world.resource::<VideoState>().playbacks.is_empty());
    assert!(world.resource::<UiVideoStreams>().is_empty());
    assert!(world
        .resource::<AssetServer>()
        .get_handle::<VideoClip>(asset_id)
        .is_none());
    let store = world.resource::<UiDocumentStore>();
    let node = store
        .get(entity)
        .expect("canvas")
        .dom
        .nodes
        .iter()
        .find(|node| node.tag == VIDEO_TAG)
        .expect("video node");
    assert_eq!(
        attr(&node.attributes, "style:background-image"),
        Some("url(\"replacement.png\")")
    );
    assert!(attr(&node.attributes, "data-position").is_none());
    assert!(attr(&node.attributes, "data-duration").is_none());

    std::fs::remove_file(video).ok();
}

#[cfg(feature = "audio")]
include!("audio_sync.rs");

/// Mark a live playback, reload a document in which the `<Video>` has moved
/// down one DOM index, and report whether the marked playback survived.
///
/// The mark is written straight onto the clock because these tests carry no
/// `Time` resource, so `dt` is zero and nothing advances on its own.
fn playback_survives_reorder(tag: &str, video_attrs: &str) -> (bool, u32) {
    const MARK: f64 = 0.037;

    let video = write_temp_video(tag);
    let element = format!(
        "<Video src=\"{}\" autoplay=\"true\" {video_attrs}/>",
        video.to_string_lossy()
    );
    let before = format!("<Panel>{element}</Panel>");
    let after = format!("<Panel><Panel/>{element}</Panel>");

    let (mut world, entity) = world_with_video(&before);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .playbacks
            .values()
            .next()
            .is_some_and(|playback| playback.clip.get().is_some())
    });
    world
        .resource_mut::<VideoState>()
        .playbacks
        .values_mut()
        .next()
        .expect("playback")
        .clock = MARK;

    reload_document(&mut world, entity, &after);
    ui_video_system(&mut world);

    let dom_index = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .expect("canvas")
        .dom
        .nodes
        .iter()
        .position(|node| node.tag == VIDEO_TAG)
        .expect("video node") as u32;
    let survived = world
        .resource::<VideoState>()
        .playbacks
        .values()
        .any(|playback| playback.clock == MARK);
    std::fs::remove_file(&video).ok();
    (survived, dom_index)
}

#[test]
fn an_authored_id_keeps_the_playback_when_the_document_is_reordered() {
    let (survived, dom_index) = playback_survives_reorder("reorder-id", "id=\"intro\"");
    assert_eq!(dom_index, 3, "the reload was supposed to move the element");
    assert!(
        survived,
        "the playback should follow the element, not its index"
    );
}

#[test]
fn without_an_authored_id_the_playback_follows_the_index() {
    let (survived, dom_index) = playback_survives_reorder("reorder-noid", "");
    assert_eq!(dom_index, 3, "the reload was supposed to move the element");
    assert!(
        !survived,
        "a positional surface is rebuilt when its index moves"
    );
}
