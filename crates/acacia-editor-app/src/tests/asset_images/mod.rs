use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use acacia_app::FrameDemand;
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_editor::dock::controller::DockState;
use acacia_editor::recent::LauncherService;
use acacia_editor::session::EditorSession;
use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::session_thread::{SessionHandle, SessionThread};
use acacia_editor_ui::thumbnails::{EditorThumbnails, ThumbnailTarget};
use acacia_loader::Handle;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_ui_mount::{MountedUIInstance, UICanvas, UIDocumentStore};
use acacia_ui_paint::UIDynamicImageSources;
use acacia_window::PRIMARY_WINDOW_ID;

use super::{ThumbnailFrames, tick};

/// Two asset tiles, each an image in a container.
const TILES: &str = r#"<!DOCTYPE html><html><body>
<div id="tile-first"><img id="image-first"></div>
<div id="tile-second"><img id="image-second"></div>
</body></html>"#;

/// A live session with no project open.
fn session(temp: &tempfile::TempDir) -> SessionThread {
    crate::initialize_editor_registry();
    let recents = temp.path().join("recent-projects.toml");
    SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(
                EditorSession::default().with_launcher(LauncherService::with_recents_path(recents)),
            )),
            managed_editor: Default::default(),
            dock: DockState::new(),
            world_views: Some(acacia_editor_host::world_view::WorldViews {
                viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            }),
            logs,
        })
        .map_err(Into::into)
    })
    .unwrap()
}

/// A world with the tiles mounted on one canvas, and that canvas.
fn tiles_world(handle: SessionHandle) -> (World, Entity) {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    let document = acacia_ui_compiler::compile_ui_document("tests/tiles.html", TILES, &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"));
    let mut world = World::new();
    world.register_component::<UICanvas>("UICanvas");
    let canvas = world.spawn();
    world.add_component(
        canvas,
        UICanvas {
            document_id: Handle::new(AssetId::new()),
            mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: None,
        },
    );
    let instance = MountedUIInstance::mount(&mut world, canvas, Arc::new(document), None);
    let mut store = UIDocumentStore::new();
    store.insert(canvas, instance);
    world.insert_resource(store);
    world.insert_resource(handle);
    world.insert_resource(FrameDemand::default());
    world.insert_resource(EditorThumbnails::default());
    world.insert_resource(UIDynamicImageSources::default());
    world.insert_resource(ThumbnailFrames::default());
    (world, canvas)
}

/// The tile named `name`, showing `asset` of `project`.
fn tile(world: &World, canvas: Entity, name: &str, project: &str, asset: &str) -> ThumbnailTarget {
    let store = world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    ThumbnailTarget {
        canvas,
        image: document.element_handle(world, &format!("image-{name}")).unwrap(),
        container: document.element_handle(world, &format!("tile-{name}")).unwrap(),
        project: project.to_owned(),
        asset: asset.to_owned(),
    }
}

/// A long job, such as an import, holds the session thread. A frame drawn
/// meanwhile with a new tile on screen does not wait for it to ask for the
/// tile's thumbnail.
#[test]
fn a_frame_drawn_while_the_session_thread_is_busy_does_not_wait_for_thumbnails() {
    let temp = tempfile::tempdir().unwrap();
    let thread = session(&temp);
    let handle = thread.handle();
    handle.run_frames(Duration::from_millis(2), std::task::Waker::noop().clone());
    let (mut world, canvas) = tiles_world(handle.clone());
    tick(&mut world);

    let (release, held) = mpsc::channel::<()>();
    let (entered, busy) = mpsc::channel();
    let holder = {
        let handle = handle.clone();
        std::thread::spawn(move || {
            handle.with_session(move |_| {
                entered.send(()).unwrap();
                let _ = held.recv();
            })
        })
    };
    busy.recv().unwrap();
    let tiles = ["first", "second"].map(|name| tile(&world, canvas, name, "project", name));
    world.resource_mut::<EditorThumbnails>().targets = tiles.to_vec();
    // A frame that waited for the session would wait for this release.
    let waited = Arc::new(AtomicBool::new(false));
    let (stop, stopped) = mpsc::channel::<()>();
    let watchdog = {
        let waited = waited.clone();
        std::thread::spawn(move || {
            if stopped.recv_timeout(Duration::from_secs(10)).is_err() {
                waited.store(true, Ordering::SeqCst);
            }
            let _ = release.send(());
        })
    };
    tick(&mut world);
    let held_frame = waited.load(Ordering::SeqCst);
    let _ = stop.send(());
    watchdog.join().unwrap();
    holder.join().unwrap();
    assert!(!held_frame, "the frame waited for the busy session thread");
    // Both tiles resolved, so the frame did name their thumbnails.
    assert_eq!(world.resource::<EditorThumbnails>().targets.len(), 2);
    thread.stop().unwrap();
}
