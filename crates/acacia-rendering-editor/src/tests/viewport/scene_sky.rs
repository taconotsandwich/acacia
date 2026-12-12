//! The scene view draws the sky the scene authors.

use acacia_editor::viewport::ViewportSurfaceKind;

use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat, Texture};
use acacia_loader::AssetServer;

use super::*;

/// A one-texel cubemap face of `rgba`, loaded the way an imported texture is.
pub fn face(r: &ViewportRenderer, rgba: [u8; 4]) -> AssetId {
    let mut atex = ATEX_MAGIC.to_vec();
    for word in [ATEX_VERSION, 1, 1, ImageFormat::Rgba8.stable_id(), 1, 4] {
        atex.extend_from_slice(&word.to_le_bytes());
    }
    atex.extend_from_slice(&rgba);
    let id = AssetId::new();
    let face = r
        .app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(id, &atex);
    assert!(face.get().is_some(), "the face loads");
    id
}

pub fn render_settled(r: &mut ViewportRenderer) -> Vec<u8> {
    r.capture_frame(
        ViewportSurfaceKind::EditorWorld,
        acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
    )
    .expect("capture a current viewport frame")
}

pub fn green_pixels(frame: &[u8]) -> usize {
    frame
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|[red, green, blue, _]| {
            *green > 96 && *green > red.saturating_add(48) && *green > blue.saturating_add(48)
        })
        .count()
}
