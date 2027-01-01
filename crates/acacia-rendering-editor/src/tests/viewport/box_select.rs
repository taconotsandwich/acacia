//! Box selection: the nodes a screen rectangle meets by their framing
//! bounds, and the marquee drawn over the rectangle.

use acacia_core::engine::ToScript;
use acacia_core::{Rect, Vector2};
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8, with_alpha};

use super::*;
use crate::viewport::box_select::MARQUEE_FILL_ALPHA;

const WIDTH: u32 = 400;
const HEIGHT: u32 = 300;

/// A 3D view looking down -Z at the origin, whose meshes are unit cubes.
fn view() -> ViewportRenderer {
    let mut renderer = ViewportRenderer::new_without_gpu(WIDTH, HEIGHT);
    install_test_view_3d(&mut renderer, Some((Vec3::splat(-0.5), Vec3::splat(0.5))), 0);
    renderer.editor_camera.frame(Vec3::ZERO, 5.0);
    renderer.editor_camera.set_angles(std::f32::consts::PI, 0.0);
    renderer
}

/// A cube node `id` at `position`.
fn cube(renderer: &mut ViewportRenderer, id: &str, position: Vec3) -> Entity {
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(position));
    renderer.entity_to_node.insert(entity, id.to_owned());
    entity
}

/// The screen rectangle spanning the world points `from` and `to`.
fn spanning(renderer: &ViewportRenderer, from: Vec3, to: Vec3) -> Rect {
    let [a, b] = [from, to].map(|point| renderer.screen_position(point).expect("in front of the view"));
    Rect::from_min_max(a.min(b).to_script(), a.max(b).to_script())
}

#[test]
fn a_rect_meets_the_cubes_its_framing_spheres_touch_and_skips_inactive_ones() {
    let mut renderer = view();
    cube(&mut renderer, "left", Vec3::new(-2.0, 0.0, 0.0));
    let middle = cube(&mut renderer, "middle", Vec3::ZERO);
    cube(&mut renderer, "right", Vec3::new(2.0, 0.0, 0.0));
    // A unit cube's framing sphere reaches half its diagonal, about 0.87,
    // from its centre.
    let reach = 3.0_f32.sqrt() * 0.5;

    let two = spanning(&renderer, Vec3::new(-2.5, -0.1, 0.0), Vec3::new(-0.3, 0.1, 0.0));
    assert_eq!(renderer.nodes_in_rect(two), ["left", "middle"]);
    let gap = 2.0 - reach;
    let one = spanning(
        &renderer,
        Vec3::new(-gap + 0.05, -0.1, 0.0),
        Vec3::new(gap - 0.05, 0.1, 0.0),
    );
    assert_eq!(renderer.nodes_in_rect(one), ["middle"]);
    let between = spanning(
        &renderer,
        Vec3::new(reach + 0.05, -0.1, 0.0),
        Vec3::new(gap - 0.05, 0.1, 0.0),
    );
    assert!(renderer.nodes_in_rect(between).is_empty(), "the gap between two cubes");

    let all = spanning(&renderer, Vec3::new(-3.0, -1.0, 0.0), Vec3::new(3.0, 1.0, 0.0));
    assert_eq!(renderer.nodes_in_rect(all), ["left", "middle", "right"]);
    renderer.app.world.set_active(middle, false);
    assert_eq!(
        renderer.nodes_in_rect(all),
        ["left", "right"],
        "an inactive node is hidden"
    );
}

#[test]
fn a_node_with_no_bounds_or_icon_is_never_met() {
    let mut renderer = ViewportRenderer::new_without_gpu(WIDTH, HEIGHT);
    install_test_view_3d(&mut renderer, None, 0);
    cube(&mut renderer, "empty", Vec3::ZERO);
    let everything = Rect::from_min_max(Vector2::ZERO, Vector2::new(WIDTH as f32, HEIGHT as f32));
    assert!(renderer.nodes_in_rect(everything).is_empty());
}

#[test]
fn the_marquee_fills_its_rect_with_the_accent_at_0_12_and_rings_it_in_the_accent() {
    let palette = ViewportPalette::from_theme();
    let mut renderer = view();
    let painted = |renderer: &ViewportRenderer| {
        let mut marks = OverlayMarks::new(WIDTH, HEIGHT);
        renderer.draw_marquee(&mut marks);
        let mut frame = vec![0; (WIDTH * HEIGHT * 4) as usize];
        marks.paint(&mut frame, None);
        frame
    };
    let pixel = |frame: &[u8], x: u32, y: u32| {
        let index = ((y * WIDTH + x) * 4) as usize;
        [frame[index], frame[index + 1], frame[index + 2], frame[index + 3]]
    };
    assert!(
        painted(&renderer).iter().all(|&byte| byte == 0),
        "no marquee, nothing drawn"
    );

    let without = renderer.authoring_overlay_marks();
    renderer.set_marquee(Some(Rect::from_min_max(
        Vector2::new(10.0, 20.0),
        Vector2::new(50.0, 60.0),
    )));
    assert_ne!(
        renderer.authoring_overlay_marks(),
        without,
        "the overlay draws the marquee"
    );
    let frame = painted(&renderer);

    let fill = rgba_u8(with_alpha(palette.accent, MARQUEE_FILL_ALPHA));
    let alpha = f32::from(fill[3]) / 255.0;
    let over_nothing = [
        (f32::from(fill[0]) * alpha).round() as u8,
        (f32::from(fill[1]) * alpha).round() as u8,
        (f32::from(fill[2]) * alpha).round() as u8,
        fill[3],
    ];
    assert_eq!(fill[3], (0.12_f32 * 255.0).round() as u8);
    for (x, y) in [(40, 30), (20, 50)] {
        assert_eq!(pixel(&frame, x, y), over_nothing, "inside at ({x}, {y})");
    }
    for (x, y) in [(10, 40), (50, 40), (30, 20), (30, 60)] {
        assert_eq!(pixel(&frame, x, y), rgba_u8(palette.accent), "the ring at ({x}, {y})");
    }
    for (x, y) in [(8, 40), (52, 40), (30, 18), (30, 62)] {
        assert_eq!(pixel(&frame, x, y), [0; 4], "outside at ({x}, {y})");
    }

    renderer.set_marquee(None);
    assert!(painted(&renderer).iter().all(|&byte| byte == 0));
}
