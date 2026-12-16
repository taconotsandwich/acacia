use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT;
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8};
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::spawn_cube_node;
use glam::Vec3;

const SIZE: u32 = 512;

fn capture(r: &mut ViewportRenderer) -> Vec<u8> {
    r.capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
        .expect("the viewport should capture a frame")
}

/// The screen bounds of the cube of side `size` at `center`.
fn screen_bounds(r: &ViewportRenderer, center: Vec3, size: f32) -> (i32, i32, i32, i32) {
    let half = size * 0.5;
    (0..8)
        .map(|index| {
            let sign = |bit: i32| if index & bit == 0 { -half } else { half };
            let corner = center + Vec3::new(sign(1), sign(2), sign(4));
            r.screen_point(corner.to_array()).expect("the cube is in view")
        })
        .fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |(x0, y0, x1, y1), [x, y]| {
            (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
        })
}

/// The pixels that differ between `before` and `after`, with their new
/// color.
fn changed(before: &[u8], after: &[u8]) -> Vec<(i32, i32, [u8; 4])> {
    before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(index, (_, b))| ((index as u32 % SIZE) as i32, (index as u32 / SIZE) as i32, *b))
        .collect()
}

fn near(bounds: (i32, i32, i32, i32), margin: i32, (x, y): (i32, i32)) -> bool {
    x >= bounds.0 - margin && x <= bounds.2 + margin && y >= bounds.1 - margin && y <= bounds.3 + margin
}

#[test]
fn the_outline_rings_the_selected_cube_and_the_hovered_one_only() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(SIZE, SIZE);
    assert!(r.gpu_ready(), "the outline is drawn on the GPU");
    // The ring is the difference between separate frames of a static scene,
    // and temporal anti-aliasing keeps jittering each frame's projection.
    assert!(
        r.app
            .world
            .resource_mut::<acacia_render::AcaciaRenderPipeline>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    r.set_gizmo_visible(false);
    let (left, right) = (Vec3::new(-0.4, 0.0, 0.0), Vec3::new(0.4, 0.0, 0.0));
    spawn_cube_node(&mut r, "left", left, 0.3);
    spawn_cube_node(&mut r, "right", right, 0.3);
    let left_bounds = screen_bounds(&r, left, 0.3);
    let right_bounds = screen_bounds(&r, right, 0.3);
    let bare = capture(&mut r);

    r.set_selection(&["left".to_string()]);
    let selected = capture(&mut r);
    let ring = changed(&bare, &selected);
    assert!(!ring.is_empty(), "the selected cube should be ringed");
    assert!(
        ring.iter().all(|&(x, y, _)| near(left_bounds, 3, (x, y))),
        "the ring should hug the selected cube and leave the other bare"
    );
    let accent = rgba_u8(ViewportPalette::from_theme().accent);
    assert!(
        ring.iter()
            .any(|(_, _, color)| color[..3].iter().zip(&accent[..3]).all(|(a, b)| a.abs_diff(*b) <= 2)),
        "the active node's ring is the accent"
    );

    let (cx, cy) = (
        (right_bounds.0 + right_bounds.2) / 2,
        (right_bounds.1 + right_bounds.3) / 2,
    );
    r.hover_gizmo(f64::from(cx), f64::from(cy));
    let hovered = capture(&mut r);
    let hover_ring = changed(&selected, &hovered);
    assert!(!hover_ring.is_empty(), "the cube under the pointer should be ringed");
    assert!(
        hover_ring.iter().all(|&(x, y, _)| near(right_bounds, 2, (x, y))),
        "the hover ring should hug the cube under the pointer"
    );

    r.orbit_view(0.0, 0.0);
    let navigating = capture(&mut r);
    assert!(
        changed(&selected, &navigating).is_empty(),
        "camera navigation hides the hover ring"
    );
}
