use std::f32::consts::TAU;
use std::time::Instant;

use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewExtension};
use acacia_editor_host::world_view::{OrientationHit, ViewAxis};
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8};
use acacia_render::OutlineKind;

use super::*;
use crate::viewport::orientation::{AXIS_REACH_PX, HOVER_MIX, VIEW_TURN, ease, toward_white, wrap_angle};

fn view() -> ViewportRenderer {
    let mut renderer = ViewportRenderer::new_without_gpu(512, 384);
    install_test_view_3d(&mut renderer, None, 0);
    renderer
}

/// The centre of `axis`'s disc, in buffer pixels.
fn disc_centre(renderer: &ViewportRenderer, axis: ViewAxis) -> (f64, f64) {
    let disc = renderer
        .orientation_discs()
        .into_iter()
        .find(|disc| disc.axis == axis)
        .expect("every axis has a disc");
    (f64::from(disc.centre.x), f64::from(disc.centre.y))
}

/// Click `axis`'s disc and let the turn run its course.
fn click(renderer: &mut ViewportRenderer, axis: ViewAxis) {
    let (x, y) = disc_centre(renderer, axis);
    assert_eq!(renderer.orientation_at(x, y), Some(OrientationHit::Axis(axis)));
    renderer.align_view(axis);
    renderer.advance_view_turn(Instant::now() + VIEW_TURN);
}

/// The world direction the view looks along.
fn looking(renderer: &ViewportRenderer) -> Vec3 {
    (renderer.editor_camera.target() - renderer.editor_camera.eye()).normalize()
}

#[test]
fn clicking_the_x_disc_faces_down_x_and_a_second_click_faces_down_negative_x() {
    let mut renderer = view();
    let pivot = renderer.editor_camera.target();
    let distance = renderer.editor_camera.eye().distance(pivot);

    click(&mut renderer, ViewAxis::PosX);
    assert!(
        looking(&renderer).abs_diff_eq(Vec3::NEG_X, 1e-5),
        "{:?}",
        looking(&renderer)
    );
    assert!(renderer.faces(ViewAxis::PosX));
    assert_eq!(renderer.editor_camera.target(), pivot);
    assert!((renderer.editor_camera.eye().distance(pivot) - distance).abs() < 1e-4);
    assert!(!renderer.pipelines_need_frame(), "the turn has ended");

    // +X now points at the viewer, so its disc sits at the widget's centre,
    // in front of -X; -Z lies to the right and +Y above.
    let centre = renderer.orientation_centre();
    let (x, y) = disc_centre(&renderer, ViewAxis::PosX);
    assert!((x as f32 - centre.x).abs() < 1e-3 && (y as f32 - centre.y).abs() < 1e-3);
    let (x, y) = disc_centre(&renderer, ViewAxis::NegZ);
    assert!((x as f32 - centre.x - AXIS_REACH_PX).abs() < 1e-3 && (y as f32 - centre.y).abs() < 1e-3);
    let (x, y) = disc_centre(&renderer, ViewAxis::PosY);
    assert!((x as f32 - centre.x).abs() < 1e-3 && (y as f32 - centre.y + AXIS_REACH_PX).abs() < 1e-3);

    click(&mut renderer, ViewAxis::PosX);
    assert!(
        looking(&renderer).abs_diff_eq(Vec3::X, 1e-5),
        "{:?}",
        looking(&renderer)
    );
    assert!(renderer.faces(ViewAxis::NegX));
}

#[test]
fn each_axis_turns_the_view_to_look_down_it() {
    for (axis, along) in [
        (ViewAxis::NegX, Vec3::X),
        (ViewAxis::PosZ, Vec3::NEG_Z),
        (ViewAxis::NegZ, Vec3::Z),
    ] {
        let mut renderer = view();
        renderer.align_view(axis);
        renderer.advance_view_turn(Instant::now() + VIEW_TURN);
        assert!(
            looking(&renderer).abs_diff_eq(along, 1e-5),
            "{axis:?}: {:?}",
            looking(&renderer)
        );
    }
    for (axis, down) in [(ViewAxis::PosY, -1.0), (ViewAxis::NegY, 1.0)] {
        let mut renderer = view();
        renderer.align_view(axis);
        renderer.advance_view_turn(Instant::now() + VIEW_TURN);
        assert!(
            looking(&renderer).y * down > 0.999,
            "{axis:?}: {:?}",
            looking(&renderer)
        );
        assert!(renderer.faces(axis));
    }
}

#[test]
fn the_turn_eases_over_its_time_and_navigation_stops_it() {
    let mut renderer = view();
    let (from, _) = renderer.editor_camera.angles();
    renderer.align_view(ViewAxis::NegZ);
    assert!(renderer.pipelines_need_frame(), "a turning view needs frames");
    renderer.advance_view_turn(Instant::now() + VIEW_TURN / 2);
    let (halfway, _) = renderer.editor_camera.angles();
    assert!(halfway > from && halfway < 0.0, "{from} -> {halfway} -> 0");
    assert!(renderer.pipelines_need_frame());

    renderer.orbit_view(0.0, 0.0);
    assert!(!renderer.pipelines_need_frame(), "navigation ends the turn");
    renderer.advance_view_turn(Instant::now() + VIEW_TURN);
    assert_eq!(renderer.editor_camera.angles().0, halfway);
}

#[test]
fn a_turn_takes_the_short_way_round() {
    let mut renderer = view();
    renderer.editor_camera.set_angles(TAU - 0.1, 0.0);
    renderer.align_view(ViewAxis::NegZ);
    renderer.advance_view_turn(Instant::now() + VIEW_TURN);
    assert!((renderer.editor_camera.angles().0 - TAU).abs() < 1e-5);
    assert!((wrap_angle(TAU - 0.1) + 0.1).abs() < 1e-5);
}

#[test]
fn ease_starts_and_ends_at_rest_and_runs_ahead_of_linear() {
    assert!(ease(0.0).abs() < 1e-4);
    assert!((ease(1.0) - 1.0).abs() < 1e-4);
    assert!(ease(0.5) > 0.75, "{}", ease(0.5));
    assert!((0..10).all(|step| ease(step as f32 / 10.0) < ease((step + 1) as f32 / 10.0)));
}

#[test]
fn the_widget_hides_in_2d_and_in_small_views() {
    let mut renderer = view();
    let centre = renderer.orientation_centre();
    let (x, y) = (f64::from(centre.x), f64::from(centre.y));
    assert!(renderer.orientation_at(x, y).is_some());
    assert_eq!(renderer.orientation_at(x - 60.0, y), None);
    renderer.set_view_mode(ViewportViewMode::D2);
    assert_eq!(renderer.orientation_at(x, y), None);

    let mut small = ViewportRenderer::new_without_gpu(200, 200);
    install_test_view_3d(&mut small, None, 0);
    let centre = small.orientation_centre();
    assert_eq!(small.orientation_at(f64::from(centre.x), f64::from(centre.y)), None);
}

#[test]
fn the_widget_sits_below_the_top_right_toolbar_and_scales() {
    let centre = view().orientation_centre();
    assert_eq!((centre.x, centre.y), (512.0 - 48.0, 84.0));
    let mut doubled = ViewportRenderer::new_without_gpu(1024, 768);
    install_test_view_3d(&mut doubled, None, 0);
    doubled.resize_display(1024, 768, 2.0);
    let centre = doubled.orientation_centre();
    assert_eq!((centre.x, centre.y), (1024.0 - 96.0, 168.0));
}

/// Picks its entity wherever the pointer rests.
struct PickEverywhere(Entity);

impl WorldViewExtension for PickEverywhere {
    fn pick_ray(&self, _context: &WorldViewContext<'_>, _origin: Vec3, _direction: Vec3) -> Option<(f32, Entity)> {
        Some((1.0, self.0))
    }
}

#[test]
fn the_widget_takes_the_pointer_before_the_scene() {
    let mut renderer = ViewportRenderer::new_without_gpu(512, 384);
    install_test_view_3d(&mut renderer, Some((Vec3::splat(-0.5), Vec3::splat(0.5))), 0);
    let node = gizmo::node_at(&mut renderer, "node", Vec3::ZERO);
    renderer.extensions.push(Box::new(PickEverywhere(node)));
    let kinds = |renderer: &ViewportRenderer| -> Vec<OutlineKind> {
        renderer
            .selection_outline()
            .shapes
            .iter()
            .map(|shape| shape.kind)
            .collect()
    };

    renderer.hover_gizmo(100.0, 300.0);
    assert_eq!(kinds(&renderer), [OutlineKind::Hovered]);
    let centre = renderer.orientation_centre();
    renderer.hover_gizmo(f64::from(centre.x), f64::from(centre.y));
    assert!(kinds(&renderer).is_empty(), "no hover ring under the widget");
}

#[test]
fn the_front_disc_draws_in_its_axis_color_and_lightens_under_the_pointer() {
    let mut renderer = view();
    let palette = ViewportPalette::from_theme();
    let (x, y) = disc_centre(&renderer, ViewAxis::PosY);
    // A point inside the +Y disc, clear of its letter.
    let (px, py) = (x as usize + 5, y as usize);
    let pixel = |renderer: &ViewportRenderer| {
        let mut frame = vec![0; 512 * 384 * 4];
        renderer.authoring_overlay_marks().paint(&mut frame, None);
        let at = (py * 512 + px) * 4;
        [frame[at], frame[at + 1], frame[at + 2]]
    };
    let expected = rgba_u8(palette.axis_y);
    assert_eq!(pixel(&renderer), [expected[0], expected[1], expected[2]]);

    renderer.hover_gizmo(x, y);
    let lighter = rgba_u8(toward_white(palette.axis_y, HOVER_MIX));
    assert_eq!(pixel(&renderer), [lighter[0], lighter[1], lighter[2]]);
}

#[test]
fn positive_y_letter_draws_its_bottom_stem_below_disc_centre() {
    let renderer = view();
    let palette = ViewportPalette::from_theme();
    let (x, y) = disc_centre(&renderer, ViewAxis::PosY);
    let mut frame = vec![0; 512 * 384 * 4];
    renderer.authoring_overlay_marks().paint(&mut frame, None);
    let px = x.floor() as usize;
    let py = (y + 2.0).floor() as usize;
    let at = (py * 512 + px) * 4;
    let letter_color = rgba_u8(palette.bg_canvas);
    assert_eq!(
        &frame[at..at + 3],
        &letter_color[..3],
        "expected Y bottom stem at ({px}, {py}) below disc centre ({x}, {y})"
    );
}
