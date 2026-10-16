use std::sync::Arc;

use acacia_editor::viewport::{
    ViewportOverlayPlane, ViewportPresentationSurface, ViewportReadiness, ViewportSurfaceKind,
    ViewportTextureId,
};
use acacia_editor_host::{
    render_coordinator::readback::ViewportReadbackFrame, viewport_contract::AuthoringOverlay,
};
use acacia_editor_ui::surfaces::SurfaceKind;

use super::{straight_alpha, SurfaceFrames};

#[test]
fn overlays_reach_the_image_source_with_straight_alpha() {
    let premultiplied = vec![
        24, 87, 77, 168, 37, 131, 118, 255, 9, 9, 9, 0, 200, 0, 0, 100,
    ];

    let straight = straight_alpha(premultiplied);

    assert_eq!(
        straight,
        [36, 132, 117, 168, 37, 131, 118, 255, 9, 9, 9, 0, 255, 0, 0, 100]
    );
}

fn world_frame(overlay: Option<AuthoringOverlay>) -> ViewportReadbackFrame {
    ViewportReadbackFrame {
        surface: ViewportPresentationSurface::cpu_readback(
            ViewportSurfaceKind::EditorWorld,
            ViewportTextureId::new(1),
            1,
            1,
            1.0,
            ViewportReadiness {
                readback_pending: false,
                completed_readbacks: 1,
            },
            ViewportOverlayPlane::Separate,
        ),
        pixels: vec![0, 0, 0, 255],
        overlay,
    }
}

fn overlay(revision: u64, pixel: [u8; 4]) -> AuthoringOverlay {
    AuthoringOverlay {
        revision,
        pixels: Arc::new(pixel.to_vec()),
    }
}

fn receive(frames: &mut SurfaceFrames, overlay: Option<AuthoringOverlay>) {
    frames.receive(
        SurfaceKind::World,
        Some(SurfaceKind::WorldOverlay),
        Some(world_frame(overlay)),
    );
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
    assert_ne!(
        shown(&frames, SurfaceKind::World).map(|(revision, _)| revision),
        first,
        "the frame beneath it is still new"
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
