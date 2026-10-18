//! The scene view shows 2D content in its 3D mode.

use std::time::Duration;

use acacia_editor::viewport::ViewportSurfaceKind;

use super::first_frame::publish_green_sprite;
use super::*;

/// A Camera2D far from the origin, and a one-unit green square at the
/// origin, which the Camera2D does not see.
fn far_camera2d_and_sprite_world(sprite_id: AssetId) -> NodeFile {
    let mut camera = node_2d(Uuid::new_v4(), [100.0, 100.0]);
    camera.components.insert(
        "Camera2D".into(),
        toml::from_str("Zoom = 1.0\nPriority = 0").unwrap(),
    );
    let mut sprite = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    sprite.components.insert(
        "SpriteRenderer".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Sprite".into(),
            acacia_binary::Value::String(sprite_id.to_string()),
        )])),
    );
    test_world(vec![camera, sprite])
}

fn is_green(pixel: [u8; 4]) -> bool {
    pixel[1] > 150 && pixel[0] < 100 && pixel[2] < 100
}

/// The 3D view draws the sprites its camera sees in the world, whatever an
/// authored Camera2D sees.
#[test]
fn the_3d_view_draws_the_sprites_it_sees_while_a_camera2d_is_active() {
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path())
        .unwrap();
    renderer.set_view_mode(ViewportViewMode::D3);
    renderer
        .set_world(&far_camera2d_and_sprite_world(sprite_id))
        .unwrap();

    let pixels = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(5))
        .unwrap();

    // The editor camera looks at the origin, where the square fills much of
    // the view.
    let green = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| is_green(**pixel))
        .count();
    assert!(
        green > 64 * 64 / 10,
        "the square at the origin should fill much of the view, but {green} pixels are green"
    );
}
