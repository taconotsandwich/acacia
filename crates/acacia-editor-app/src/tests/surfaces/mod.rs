use std::sync::Arc;

use acacia_editor_host::viewport_contract::AuthoringOverlay;
use acacia_editor_ui::surfaces::SurfaceKind;

use super::{SurfaceFrames, straight_alpha};

#[cfg(feature = "editor-package-acacia-rendering3d")]
mod texture_publication;

#[test]
fn overlays_reach_the_image_source_with_straight_alpha() {
    let premultiplied = vec![
        24, 87, 77, 168, 37, 131, 118, 255, 9, 9, 9, 0, 200, 0, 0, 100,
    ];

    let straight = straight_alpha(premultiplied);

    assert_eq!(
        straight,
        [
            36, 132, 117, 168, 37, 131, 118, 255, 9, 9, 9, 0, 255, 0, 0, 100
        ]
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
