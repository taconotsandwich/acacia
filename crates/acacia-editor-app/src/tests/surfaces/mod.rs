use acacia_core::engine::EntityBits;
use std::sync::Arc;

use acacia_editor_host::viewport_contract::AuthoringOverlay;
use acacia_editor_ui::surfaces::SurfaceKind;
use acacia_ui_paint::UIDynamicSourceId;

use super::{SurfaceFrames, straight_alpha};

#[cfg(feature = "editor-package-acacia-rendering3d")]
mod texture_publication;

#[test]
fn a_session_told_to_close_asks_the_shell_to_quit() {
    use acacia_editor_host::document_workflow::DocumentIntent;
    use acacia_editor_protocol::{EditorHostRequest, routes::api};
    use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};
    use std::time::{Duration, Instant};

    let (thread, _logs) = crate::presentation::tests::live_session();
    let session = thread.handle();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(session.clone());
    world.insert_resource(SurfaceFrames::default());
    world.insert_resource(EditorPlatform::default());
    world.insert_resource(acacia_editor_ui::surfaces::EditorSurfaces::default());
    world.insert_resource(acacia_editor_ui::authoring::EditorAuthoring::default());
    world.insert_resource(acacia_editor_ui::workflow::EditorWorkflow::default());
    world.insert_resource(acacia_editor_ui::profiler::EditorProfiler::default());
    session.run_frames(Duration::from_millis(2), std::task::Waker::noop().clone());

    let closed = session.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_CLOSE));
    assert!(closed.is_success(), "{closed:?}");

    let started = Instant::now();
    while world.resource::<EditorPlatform>().requests.is_empty() {
        assert!(started.elapsed() < Duration::from_secs(30), "the shell was never asked");
        std::thread::sleep(Duration::from_millis(2));
        super::receive(&mut world);
    }
    let platform = world.resource::<EditorPlatform>();
    assert!(matches!(
        platform.requests.as_slice(),
        [PlatformRequest::Document(DocumentIntent::Quit)]
    ));
    assert!(!platform.dialog_open, "the quit itself finds out whether to ask");
    thread.stop().unwrap();
}

#[test]
fn overlays_reach_the_image_source_with_straight_alpha() {
    let premultiplied = vec![24, 87, 77, 168, 37, 131, 118, 255, 9, 9, 9, 0, 200, 0, 0, 100];

    let straight = straight_alpha(premultiplied);

    assert_eq!(
        straight,
        [36, 132, 117, 168, 37, 131, 118, 255, 9, 9, 9, 0, 255, 0, 0, 100]
    );
}

fn overlay(revision: u64, pixel: [u8; 4]) -> AuthoringOverlay {
    AuthoringOverlay {
        revision,
        pixels: Arc::new(pixel.to_vec()),
    }
}

/// Take in the overlay over a new World frame, as a frame the renderer
/// published is taken in.
fn receive(frames: &mut SurfaceFrames, overlay: Option<AuthoringOverlay>) {
    frames.revision += 1;
    frames.overlay(SurfaceKind::WorldOverlay, 1, 1, overlay);
}

fn shown(frames: &SurfaceFrames, kind: SurfaceKind) -> Option<(u64, &[u8])> {
    frames
        .images
        .iter()
        .find(|image| image.kind == kind)
        .map(|image| (image.revision, image.pixels.as_slice()))
}

#[test]
fn a_repeated_overlay_keeps_the_image_already_uploaded() {
    let mut frames = SurfaceFrames::default();
    let drawn = overlay(1, [255, 0, 0, 255]);
    receive(&mut frames, Some(drawn.clone()));
    let first = shown(&frames, SurfaceKind::WorldOverlay).map(|(revision, _)| revision);

    receive(&mut frames, Some(drawn));

    assert_eq!(
        shown(&frames, SurfaceKind::WorldOverlay).map(|(revision, _)| revision),
        first,
        "an overlay the renderer did not paint again should not be uploaded again"
    );
}

#[test]
fn a_repainted_overlay_replaces_the_shown_one() {
    let mut frames = SurfaceFrames::default();
    receive(&mut frames, Some(overlay(1, [255, 0, 0, 255])));

    receive(&mut frames, Some(overlay(2, [0, 255, 0, 255])));

    assert_eq!(
        shown(&frames, SurfaceKind::WorldOverlay).map(|(_, pixels)| pixels),
        Some([0, 255, 0, 255].as_slice())
    );
}

#[test]
fn an_overlay_that_draws_nothing_removes_the_shown_one() {
    let mut frames = SurfaceFrames::default();
    receive(&mut frames, Some(overlay(1, [255, 0, 0, 255])));

    receive(&mut frames, None);

    assert!(shown(&frames, SurfaceKind::WorldOverlay).is_none());
}

#[test]
fn a_new_picture_asks_for_the_window_that_shows_its_surface_once() {
    let window = |id| acacia_core::engine::window_id_from_raw(id);
    let element = acacia_core::Entity::PLACEHOLDER;
    let mut frames = SurfaceFrames {
        active: vec![
            (SurfaceKind::World, UIDynamicSourceId::new(window(0), element)),
            (SurfaceKind::AssetPreview, UIDynamicSourceId::new(window(2), element)),
        ],
        ..SurfaceFrames::default()
    };
    let picture = image::RgbaImage::new(1, 1);
    let mut asked_for = |kind| {
        frames.still(kind, SurfaceKind::AssetOverlay, &picture);
        let windows: Vec<_> = frames.take_renewed_windows().into_iter().collect();
        assert!(frames.take_renewed_windows().is_empty());
        windows
    };

    assert_eq!(asked_for(SurfaceKind::AssetPreview), [window(2)]);
    assert_eq!(asked_for(SurfaceKind::World), [window(0)]);
    assert_eq!(asked_for(SurfaceKind::GameView), [], "no window shows it");
}
