use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use super::*;
use crate::clip::{VideoClip, VideoClipLoader};
use crate::events::VideoEventKind;
use crate::format::VideoCodec;
use crate::session::{PlaybackSession, VideoPlaybackState, VideoReadiness};
use acacia_loader::AssetServer;
use acacia_ui_mount::systems::canvas_sync::{UICanvasBuildConfig, build_canvas_state_from_doc};
use acacia_ui_mount::{RenderMode, UIDocumentStore, UIWorldViews};
use acacia_ui_paint::UIImageSource;
const VIDEO_TAG: &str = "video";
use acacia_ecs::World;
use acacia_loader::{MemoryProvider, TomlCatalog};

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/stereo_audio.webm");
const FULL_RANGE: &[u8] = include_bytes!("../../decode/fixtures/full_range.webm");

use crate::workloads::audio_fixture::{RemoveOnDrop, write_temp_video};

fn world_with_video(markup: &str) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    let mut state = VideoState::new();
    // These worlds stand in for a development host, and the fixtures they read
    // are written to the system temporary directory. Naming it here is the
    // policy working rather than being worked around: nothing outside it is
    // readable, and a test that wants a refusal simply names a path elsewhere.
    state.allow_filesystem_root(std::env::temp_dir());
    world.insert_resource(state);
    let mut server = AssetServer::new();
    server.register_loader(VideoClipLoader);
    world.insert_resource(server);
    world.insert_resource(UIDocumentStore::new());
    let mut extensions = acacia_ui_mount::UIMountedExtensions::new();
    extensions.register(Box::new(crate::VideoUIExtension));
    world.insert_resource(extensions);

    let entity = world.spawn();
    let canvas = build_canvas(&mut world, entity, markup);
    world
        .get_resource_mut::<UIDocumentStore>()
        .expect("document store")
        .insert(entity, canvas);
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut world);
    (world, entity)
}

fn video_index(world: &World, canvas: &acacia_ui_mount::MountedUIInstance) -> acacia_core::Entity {
    let views = UIWorldViews::new(world);
    let view = views.tree(canvas);
    view.pre_order()
        .find(|&entity| view.tag(entity) == VIDEO_TAG)
        .expect("video node")
}

fn set_video_value(world: &mut World, entity: acacia_core::Entity, key: &str, value: &str) {
    UIDocumentStore::with_instance_mut(world, entity, |world, canvas| {
        let index = video_index(world, canvas);
        canvas.set_value_slot(world, index, key, value);
    })
    .expect("canvas");
}

fn set_video_src(world: &mut World, entity: acacia_core::Entity, src: &str) {
    set_video_value(world, entity, "src", src);
}

fn control(
    world: &mut World,
    entity: acacia_core::Entity,
    action: impl FnOnce(&mut VideoState, crate::VideoSurface) -> Result<(), crate::VideoSurfaceError>,
) {
    let mut state = world.resource_mut::<VideoState>();
    let surface = state
        .surface_ids()
        .find(|id| id.entity() == entity)
        .expect("surface")
        .surface();
    action(&mut state, surface).expect("the surface is observed");
}

/// Swap the canvas under an entity, the way a hot reload does.
fn reload_document(world: &mut World, entity: acacia_core::Entity, markup: &str) {
    let canvas = build_canvas(world, entity, markup);
    UIDocumentStore::mount(world, entity, canvas);
    acacia_ui_mount::systems::style::ui_style_resolution_system(world);
}

fn build_canvas(world: &mut World, entity: acacia_core::Entity, markup: &str) -> acacia_ui_mount::MountedUIInstance {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[crate::video_authoring_fragment()])
        .expect("video authoring manifest");
    let doc =
        acacia_ui_compiler::compile_ui_document("test/video.html", &format!("<!DOCTYPE html>{markup}"), &manifest)
            .expect("video document compiles");
    build_canvas_state_from_doc(
        world,
        entity,
        &doc,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_core::WindowId::PRIMARY,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [0.0, 0.0],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    )
}

/// How many surfaces currently hold a decoder.
fn streaming_count(world: &World) -> usize {
    world
        .resource::<VideoState>()
        .sessions
        .values()
        .filter(|session| session.stream().is_some())
        .count()
}

fn update_until(world: &mut World, condition: impl Fn(&World) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        world.resource::<AssetServer>().process_dependencies();
        acacia_ui_mount::ui_extension_system(world);
        if condition(world) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "video update timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn install_catalog_with_provider(
    world: &mut World,
    key: &str,
    asset_id: acacia_core::AssetId,
    size: usize,
    provider: impl acacia_loader::AssetProvider,
) {
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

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
"#
    ))
    .expect("video catalog");
    let mut server = world.resource_mut::<AssetServer>();
    server.add_catalog(catalog);
    server.add_provider(provider);
}

fn install_catalog_video(world: &mut World, key: &str, asset_id: acacia_core::AssetId, bytes: &[u8]) {
    let mut provider = MemoryProvider::new();
    provider.insert(asset_id, bytes.to_vec());
    install_catalog_with_provider(world, key, asset_id, bytes.len(), provider);
}

struct LoadGate {
    state: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}

impl LoadGate {
    fn release(&self) {
        let (released, notify) = &*self.state;
        *released.lock().expect("load gate lock") = true;
        notify.notify_all();
    }
}

impl Drop for LoadGate {
    fn drop(&mut self) {
        self.release();
    }
}

struct GatedProvider {
    id: acacia_core::AssetId,
    bytes: Vec<u8>,
    gate: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}

impl acacia_loader::AssetProvider for GatedProvider {
    fn can_serve(&self, _group: &acacia_loader::GroupDescriptor, entry: &acacia_loader::CatalogEntry) -> bool {
        entry.asset_id == self.id
    }

    fn fetch(
        &self,
        _group: &acacia_loader::GroupDescriptor,
        entry: &acacia_loader::CatalogEntry,
    ) -> Result<Vec<u8>, acacia_loader::AssetError> {
        if entry.asset_id != self.id {
            return Err(acacia_loader::AssetError::NotFound(format!(
                "asset {} not in gated provider",
                entry.asset_id
            )));
        }
        let (released, notify) = &*self.gate;
        let mut guard = released.lock().expect("load gate lock");
        while !*guard {
            guard = notify.wait(guard).expect("load gate wait");
        }
        Ok(self.bytes.clone())
    }
}

fn install_gated_catalog_video(world: &mut World, key: &str, asset_id: acacia_core::AssetId, bytes: &[u8]) -> LoadGate {
    let state = std::sync::Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let provider = GatedProvider {
        id: asset_id,
        bytes: bytes.to_vec(),
        gate: std::sync::Arc::clone(&state),
    };
    install_catalog_with_provider(world, key, asset_id, bytes.len(), provider);
    LoadGate { state }
}

#[test]
fn creates_streaming_playback_and_marks_node() {
    let key = "project://assets/videos/intro.webm";
    let asset_id = acacia_core::AssetId::new();
    let markup = format!("<div name=\"root\"><Video name=\"screen\" src=\"{key}\" autoplay=\"true\" /></div>");
    let (mut world, entity) = world_with_video(&markup);
    install_catalog_video(&mut world, key, asset_id, WEBM);

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });

    let (id, handle) = {
        let state = world.resource::<VideoState>();
        let (id, session) = state.sessions.iter().next().expect("session");
        let id = id.clone();
        assert_eq!(session.clip().id(), asset_id);
        assert_eq!(session.state(), VideoPlaybackState::Playing);
        let clip = session.clip().get().expect("clip loaded");
        assert_eq!((clip.width, clip.height), (64, 64));
        assert_eq!(clip.codec, VideoCodec::Av1);
        assert_eq!(
            state
                .events
                .iter()
                .filter(|event| matches!(event.kind, VideoEventKind::Started))
                .count(),
            1
        );
        (id, session.clip().clone())
    };
    assert!(
        world
            .resource::<VideoState>()
            .sessions
            .get(&id)
            .and_then(|session| session.presented())
            .is_some()
    );

    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    assert!(canvas.dynamic_image_at(&world, video_index(&world, canvas)).is_some());
    drop(store);

    assert!(acacia_loader::engine::handle_reload_with(
        &handle,
        VideoClip::from_bytes_internal(WEBM).expect("replacement clip")
    ));
    let replacement = handle.get().expect("replacement loaded");
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .get(&id)
            .and_then(|session| session.stream())
            .is_some_and(|stream| stream.matches_clip(&replacement) && stream.current().is_some())
    });
    assert!(
        world
            .resource::<VideoState>()
            .sessions
            .get(&id)
            .and_then(|session| session.stream())
            .expect("replacement stream")
            .matches_clip(&replacement)
    );

    drop(replacement);
    drop(handle);
    set_video_src(&mut world, entity, "");
    acacia_ui_mount::ui_extension_system(&mut world);
    assert!(
        world
            .resource::<AssetServer>()
            .get_handle::<VideoClip>(asset_id)
            .is_some()
    );
}

#[test]
fn supports_multiple_video_surfaces() {
    let first = write_temp_video("multiple-first");
    let second = write_temp_video("multiple-second");
    let first_src = first.to_string_lossy().into_owned();
    let second_src = second.to_string_lossy().into_owned();
    let markup = format!(
        "<div><Video src=\"{}\" autoplay=\"true\"/><Video src=\"{}\" autoplay=\"true\"/></div>",
        first_src, second_src
    );
    let (mut world, _) = world_with_video(&markup);

    acacia_ui_mount::ui_extension_system(&mut world);

    assert_eq!(streaming_count(&world), 2);
    {
        let state = world.resource::<VideoState>();
        assert_eq!(state.sessions.len(), 2);
        let ids: Vec<_> = state.sessions.keys().cloned().collect();
        let scratch = world.resource::<VideoUIScratch>();
        let keys: std::collections::HashSet<_> = ids.iter().map(|id| scratch.surface_keys[id]).collect();
        assert_eq!(keys.len(), 2);
        let asset_ids: std::collections::HashSet<_> =
            state.sessions.values().map(|session| session.clip().id()).collect();
        assert_eq!(
            asset_ids.len(),
            2,
            "distinct source paths own independent hot-reload identities"
        );
    }
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .all(|session| session.presented().is_some())
    });

    std::fs::write(&first, FULL_RANGE).expect("replace only the first source");
    update_until(&mut world, |world| {
        world.resource::<VideoState>().sessions.values().any(|session| {
            session.src() == first_src
                && session
                    .presented()
                    .is_some_and(|presented| presented.frame.color.range == crate::decode::ColorRange::Full)
        })
    });
    let second_range = world
        .resource::<VideoState>()
        .sessions
        .values()
        .find(|session| session.src() == second_src)
        .and_then(|session| session.presented())
        .expect("second source remains presented")
        .frame
        .color
        .range;
    assert_eq!(second_range, crate::decode::ColorRange::Limited);

    std::fs::remove_file(first).ok();
    std::fs::remove_file(second).ok();
}

#[test]
fn missing_source_reports_error() {
    let video = std::env::temp_dir().join(format!("acacia-video-ui-missing-{}.webm", acacia_core::AssetId::new()));
    std::fs::remove_file(&video).ok();
    let markup = format!(
        "<div><Video src=\"{}\" autoplay=\"true\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    let state = world.resource::<VideoState>();
    assert!(state.sessions.is_empty());
    let error_count = state
        .events
        .iter()
        .filter(|event| matches!(event.kind, VideoEventKind::Error))
        .count();
    assert_eq!(error_count, 1);
    drop(state);

    acacia_ui_mount::ui_extension_system(&mut world);
    let repeated_count = {
        let state = world.resource::<VideoState>();
        state
            .events
            .iter()
            .filter(|event| matches!(event.kind, VideoEventKind::Error))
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
    assert_eq!(state.sessions.len(), 1);
    assert_eq!(
        state.sessions.values().next().expect("session").state(),
        VideoPlaybackState::Playing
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
        "<div><Video id=\"clip\" src=\"{}\" style=\"background-image: url(poster.png)\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);
    assert_eq!(streaming_count(&world), 1);
    let asset_id = world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .expect("session")
        .clip()
        .id();
    let replacement = format!(
        "<div><Video id=\"clip\" src=\"{}\" style=\"background-image: url(replacement.png)\"/></div>",
        video.to_string_lossy()
    );
    reload_document(&mut world, entity, &replacement);
    acacia_ui_mount::ui_extension_system(&mut world);
    set_video_src(&mut world, entity, "");
    acacia_ui_mount::ui_extension_system(&mut world);
    assert!(world.resource::<VideoState>().sessions.is_empty());
    assert_eq!(streaming_count(&world), 0);
    assert!(
        world
            .resource::<AssetServer>()
            .get_handle::<VideoClip>(asset_id)
            .is_none()
    );
    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    let video_node = video_index(&world, canvas);
    let views = UIWorldViews::new(&world);
    assert!(views.tree(canvas).image_source(video_node).is_none());
    assert_eq!(
        canvas.style(&world, video_node).background_image,
        [acacia_ui_style::BackgroundImage::Url("replacement.png".to_owned())]
    );
    std::fs::remove_file(video).ok();
}

#[test]
fn clearing_one_transient_surface_releases_its_clip_when_another_uses_a_different_clip() {
    let first = write_temp_video("transient-release-first");
    let second = write_temp_video("transient-release-second");
    let first_markup = format!("<div><Video src=\"{}\"/></div>", first.to_string_lossy());
    let second_markup = format!("<div><Video src=\"{}\"/></div>", second.to_string_lossy());
    let (mut world, entity_one) = world_with_video(&first_markup);
    let entity_two = world.spawn();
    let second_canvas = build_canvas(&mut world, entity_two, &second_markup);
    world
        .get_resource_mut::<UIDocumentStore>()
        .expect("document store")
        .insert(entity_two, second_canvas);
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut world);
    update_until(&mut world, |world| {
        let state = world.resource::<VideoState>();
        state.sessions.len() == 2 && state.sessions.values().all(|session| session.clip().get().is_some())
    });

    let asset_one = world
        .resource::<VideoState>()
        .sessions
        .iter()
        .find(|(id, _)| id.entity() == entity_one)
        .map(|(_, session)| session.clip().id())
        .expect("first session");
    let asset_two = world
        .resource::<VideoState>()
        .sessions
        .iter()
        .find(|(id, _)| id.entity() == entity_two)
        .map(|(_, session)| session.clip().id())
        .expect("second session");
    assert_ne!(asset_one, asset_two);

    set_video_src(&mut world, entity_one, "");
    acacia_ui_mount::ui_extension_system(&mut world);
    let server = world.resource::<AssetServer>();
    assert!(
        server.get_handle::<VideoClip>(asset_one).is_none(),
        "clearing the first transient surface must release its own clip"
    );
    assert!(
        server.get_handle::<VideoClip>(asset_two).is_some(),
        "the second transient surface clip must remain alive"
    );

    std::fs::remove_file(first).ok();
    std::fs::remove_file(second).ok();
}

#[test]
fn clearing_one_transient_surface_drops_its_file_watcher_while_another_stays_active() {
    let first = RemoveOnDrop(write_temp_video("watched-release-first"));
    let second = RemoveOnDrop(write_temp_video("watched-release-second"));
    let first_src = first.0.to_string_lossy().into_owned();
    let first_markup = format!("<div><Video src=\"{first_src}\"/></div>");
    let second_markup = format!("<div><Video src=\"{}\"/></div>", second.0.to_string_lossy());
    let (mut world, entity_one) = world_with_video(&first_markup);
    let entity_two = world.spawn();
    let second_canvas = build_canvas(&mut world, entity_two, &second_markup);
    world
        .get_resource_mut::<UIDocumentStore>()
        .expect("document store")
        .insert(entity_two, second_canvas);
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut world);
    update_until(&mut world, |world| {
        let state = world.resource::<VideoState>();
        state.sessions.len() == 2 && state.sessions.values().all(|session| session.clip().get().is_some())
    });

    set_video_src(&mut world, entity_one, "");
    acacia_ui_mount::ui_extension_system(&mut world);

    std::fs::write(&first.0, FULL_RANGE).expect("replace cleared source on disk");
    set_video_src(&mut world, entity_one, &first_src);
    acacia_ui_mount::ui_extension_system(&mut world);
    let queued = world.resource::<VideoState>().events.len();
    world.resource_mut::<VideoState>().events.drain_front(queued);

    acacia_ui_mount::ui_extension_system(&mut world);
    let events = &world.resource::<VideoState>().events;
    assert!(
        !events
            .iter()
            .any(|event| matches!(event.kind, VideoEventKind::SourceReplaced)),
        "stale file watcher triggered a spurious reload: {events:?}"
    );
}

include!("transport.rs");

include!("lifecycle.rs");

include!("presentation.rs");

include!("element.rs");

include!("visibility.rs");

include!("reload.rs");

include!("sandbox.rs");

mod stress_soak;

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
    let before = format!("<div>{element}</div>");
    let after = format!("<div><div></div>{element}</div>");

    let (mut world, entity) = world_with_video(&before);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.clip().get().is_some())
    });
    world
        .resource_mut::<VideoState>()
        .sessions
        .values_mut()
        .next()
        .expect("session")
        .park_at(MARK);

    reload_document(&mut world, entity, &after);
    acacia_ui_mount::ui_extension_system(&mut world);

    let dom_index = {
        let store = world.resource::<UIDocumentStore>();
        let canvas = store.get(entity).expect("canvas");
        let views = UIWorldViews::new(&world);
        let view = views.tree(canvas);
        view.pre_order()
            .position(|node| view.tag(node) == VIDEO_TAG)
            .expect("video node") as u32
    };
    let survived = world
        .resource::<VideoState>()
        .sessions
        .values()
        .any(|session| session.position() == MARK);
    std::fs::remove_file(&video).ok();
    (survived, dom_index)
}

#[test]
fn an_authored_id_keeps_the_playback_when_the_document_is_reordered() {
    let (survived, dom_index) = playback_survives_reorder("reorder-id", "id=\"intro\"");
    assert_eq!(dom_index, 4, "the reload was supposed to move the element");
    assert!(survived, "the playback should follow the element, not its index");
}

#[test]
fn without_an_authored_id_the_playback_follows_the_index() {
    let (survived, dom_index) = playback_survives_reorder("reorder-noid", "");
    assert_eq!(dom_index, 4, "the reload was supposed to move the element");
    assert!(!survived, "a positional surface is rebuilt when its index moves");
}

#[test]
fn dynamic_source_action_and_backing_transform_handle_nv12_format_and_padding() {
    use crate::ui::bind::upload_extent_and_transform;
    use crate::ui::presentation::{DynamicSourceAction, dynamic_source_action};
    use acacia_ui_paint::{UIDynamicSourceFormat, UIDynamicSourceId};

    let id = UIDynamicSourceId::new(
        acacia_core::engine::window_id_from_raw(1),
        acacia_core::Entity::new(1, 1),
    );
    assert_eq!(
        dynamic_source_action(None, None, UIDynamicSourceFormat::Nv12),
        DynamicSourceAction::Attach
    );
    assert_eq!(
        dynamic_source_action(Some(id), Some(UIDynamicSourceFormat::Nv12), UIDynamicSourceFormat::Nv12),
        DynamicSourceAction::Reuse(id)
    );
    assert_eq!(
        dynamic_source_action(
            Some(id),
            Some(UIDynamicSourceFormat::Nv12),
            UIDynamicSourceFormat::Yuv420Planar
        ),
        DynamicSourceAction::Reattach
    );
    assert_eq!(
        dynamic_source_action(Some(id), None, UIDynamicSourceFormat::Nv12),
        DynamicSourceAction::Reattach
    );

    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    assert_eq!(
        upload_extent_and_transform([64, 48], [64, 48], identity),
        (64, 48, identity)
    );
    let (w, h, wide) = upload_extent_and_transform([63, 48], [64, 48], identity);
    assert_eq!((w, h), (64, 48));
    assert!((wide[0] - 63.0 / 64.0).abs() < 1e-6);
    assert_eq!(wide[3], 1.0);
    let (w2, h2, tall) = upload_extent_and_transform([64, 47], [64, 48], identity);
    assert_eq!((w2, h2), (64, 48));
    assert_eq!(tall[0], 1.0);
    assert!((tall[3] - 47.0 / 48.0).abs() < 1e-6);

    let mut uploads = crate::ui::scratch::Uploads::default();
    let surface = VideoSurfaceId::authored(acacia_core::Entity::new(1, 1), "clip");
    assert_eq!(
        crate::ui::bind::resolve_upload_revision(&mut uploads, &surface, 1, 10, identity),
        (false, 1)
    );
    assert_eq!(
        crate::ui::bind::resolve_upload_revision(&mut uploads, &surface, 1, 10, identity),
        (true, 1)
    );
    let moved = [0.5, 0.0, 0.0, 1.0, 0.0, 0.0];
    assert_eq!(
        crate::ui::bind::resolve_upload_revision(&mut uploads, &surface, 1, 10, moved),
        (false, 1)
    );
    assert_eq!(
        crate::ui::bind::resolve_upload_revision(&mut uploads, &surface, 1, 11, moved),
        (false, 2)
    );
    assert_eq!(
        crate::ui::bind::resolve_upload_revision(&mut uploads, &surface, 2, 11, moved),
        (false, 3)
    );
}
