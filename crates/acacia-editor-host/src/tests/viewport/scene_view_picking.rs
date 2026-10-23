//! The scene view picks, outlines and frames 2D and 3D nodes in either
//! mode, through the camera it draws from.

use super::super::camera::{perspective_projection, view_projection};
use super::super::drawing::{project_world_point, OverlayMarks};
use super::*;

/// A 64-pixel sprite at 100 pixels per unit: 0.64 units a side.
fn sprite_064() -> acacia_render2d::SpriteRenderer {
    acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
}

/// A cube node of side `size` centred at `position`.
pub(super) fn spawn_cube_node(
    r: &mut ViewportRenderer,
    id: &str,
    position: Vec3,
    size: f32,
) -> Entity {
    let mesh = Handle::<Mesh>::new(AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(cube_mesh());
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    r.app.world.add_component(
        entity,
        GlobalTransform3D {
            position,
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(size),
        },
    );
    r.entity_to_node.insert(entity, id.to_string());
    entity
}

fn pick_at_world(r: &ViewportRenderer, world: Vec2) -> Option<String> {
    let pixel = world_to_pixel(r, world);
    r.pick_node_at(pixel.x, pixel.y)
}

/// The bounds, as (x0, y0, x1, y1), of what the selection outline paints.
fn selection_outline(r: &ViewportRenderer) -> Option<(i32, i32, i32, i32)> {
    let mut marks = OverlayMarks::new(r.width, r.height);
    r.draw_selection_overlay(&mut marks);
    let mut pixels = vec![0; (r.width * r.height * 4) as usize];
    marks.paint(&mut pixels, None);
    let width = r.width as usize;
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[3] != 0)
        .map(|(index, _)| ((index % width) as i32, (index / width) as i32))
        .fold(None, |bounds, (x, y)| {
            let (x0, y0, x1, y1) = bounds.unwrap_or((x, y, x, y));
            Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y)))
        })
}

/// The 2D view's screen bounds of the world rect from `min` to `max`.
fn screen_bounds_2d(r: &ViewportRenderer, min: Vec2, max: Vec2) -> (i32, i32, i32, i32) {
    let a = world_to_pixel(r, min);
    let b = world_to_pixel(r, max);
    (
        a.x.min(b.x).round() as i32,
        a.y.min(b.y).round() as i32,
        a.x.max(b.x).round() as i32,
        a.y.max(b.y).round() as i32,
    )
}

fn assert_bounds_near(actual: Option<(i32, i32, i32, i32)>, expected: (i32, i32, i32, i32)) {
    let actual = actual.expect("the selection should paint an outline");
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    assert!(
        near(actual.0, expected.0)
            && near(actual.1, expected.1)
            && near(actual.2, expected.2)
            && near(actual.3, expected.3),
        "the outline spans {actual:?}, the node {expected:?}"
    );
}

/// The default editor camera looks at the origin from (1, 1, 1), so the
/// centre ray crosses the z = 0 plane at the origin.
#[test]
fn the_3d_view_picks_a_sprite_where_the_ray_crosses_its_plane() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite_064());

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("sprite"));
    assert_eq!(r.pick_node_at(2.0, 2.0), None);
}

#[test]
fn the_3d_view_picks_the_nearer_of_a_sprite_and_a_mesh() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite_064());
    let cube = spawn_cube_node(&mut r, "cube", Vec3::splat(-0.5), 0.2);

    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("sprite"),
        "the sprite lies between the camera and the cube"
    );

    r.app.world.add_component(cube, at(Vec3::splat(0.5)));
    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("cube"),
        "the cube lies between the camera and the sprite"
    );
}

/// At zoom 1 and 100 pixels per unit the 256-pixel view spans 2.56 units.
#[test]
fn the_2d_view_picks_a_mesh_through_its_orthographic_camera() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_cube_node(&mut r, "cube", Vec3::ZERO, 1.0);
    let small =
        acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(32.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::splat(0.25), small);
    r.configure_editor_camera_2d();

    assert_eq!(
        pick_at_world(&r, Vec2::splat(-0.25)).as_deref(),
        Some("cube")
    );
    assert_eq!(
        pick_at_world(&r, Vec2::splat(0.25)).as_deref(),
        Some("sprite"),
        "the 2D layer draws over the 3D world"
    );
    assert_eq!(pick_at_world(&r, Vec2::splat(1.0)), None);
}

#[test]
fn the_2d_view_outlines_a_selected_mesh_where_it_draws_it() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_cube_node(&mut r, "cube", Vec3::new(-0.6, 0.6, 0.0), 0.4);
    spawn_sprite_node(&mut r, "sprite", Vec2::new(0.6, -0.6), sprite_064());
    r.configure_editor_camera_2d();
    r.set_selection(Some("cube".to_string()));

    assert_bounds_near(
        selection_outline(&r),
        screen_bounds_2d(&r, Vec2::new(-0.8, 0.4), Vec2::new(-0.4, 0.8)),
    );
}

#[test]
fn the_2d_view_outlines_a_selected_sprite() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_sprite_node(&mut r, "sprite", Vec2::new(0.5, -0.25), sprite_064());
    r.configure_editor_camera_2d();
    r.set_selection(Some("sprite".to_string()));

    assert_bounds_near(
        selection_outline(&r),
        screen_bounds_2d(&r, Vec2::new(0.18, -0.57), Vec2::new(0.82, 0.07)),
    );
}

/// The outline is the sprite's square on the z = 0 plane, seen by the orbit
/// camera in perspective.
#[test]
fn the_3d_view_outlines_a_selected_sprite() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite_064());
    r.set_selection(Some("sprite".to_string()));

    let view_proj = view_projection(
        &r.editor_camera.global_transform(),
        perspective_projection(1.0),
    );
    let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
        project_world_point(Vec3::new(0.32 * x, 0.32 * y, 0.0), view_proj, 256.0, 256.0)
            .expect("the square is in view")
    });
    let expected = square.iter().fold(
        (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
        |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
    );
    assert_bounds_near(selection_outline(&r), expected);
}

/// The 3D view frames a node from 2.5 times its bounding radius with a
/// 60-degree field of view, so it shows 2 * 2.5 * tan(30 degrees) radii of
/// height there. Framing in the 2D view shows the same.
fn framed_height(radius: f32) -> f32 {
    2.0 * 2.5 * radius * (std::f32::consts::FRAC_PI_6).tan()
}

#[test]
fn framing_in_the_2d_view_zooms_to_fit_the_node() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_sprite_node(&mut r, "sprite", Vec2::new(3.0, 4.0), sprite_064());
    spawn_cube_node(&mut r, "cube", Vec3::new(-2.0, 1.0, 0.0), 2.0);

    assert!(r.frame_node("sprite"));
    assert_eq!(r.editor_camera_2d_position, Vec2::new(3.0, 4.0));
    let height = r.editor_camera_2d_world_height.expect("a framed 2D view");
    let sprite_radius = 0.32 * std::f32::consts::SQRT_2;
    assert!(
        (height - framed_height(sprite_radius)).abs() < 1e-4,
        "the 2D view should fit the sprite, shows {height} units"
    );

    assert!(r.frame_node("cube"));
    assert_eq!(r.editor_camera_2d_position, Vec2::new(-2.0, 1.0));
    let height = r.editor_camera_2d_world_height.expect("a framed 2D view");
    let cube_radius = 3.0_f32.sqrt();
    assert!(
        (height - framed_height(cube_radius)).abs() < 1e-4,
        "the 2D view should fit the cube, shows {height} units"
    );
}

/// A sprite pivoted at its bottom-left corner is framed at its centre.
#[test]
fn framing_in_the_3d_view_fits_a_sprite() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    let cornered = sprite_064().with_pivot(acacia_render2d::PivotMode::Override(Vec2::ZERO));
    spawn_sprite_node(&mut r, "sprite", Vec2::new(3.0, 4.0), cornered);

    assert!(r.frame_node("sprite"));
    let target = r.camera().target();
    assert!(
        (target - Vec3::new(3.32, 4.32, 0.0)).length() < 1e-4,
        "framed at {target:?}"
    );
    let distance = (r.camera().eye() - target).length();
    assert!(
        (distance - 2.5 * 0.32 * std::f32::consts::SQRT_2).abs() < 1e-4,
        "framed from {distance} units"
    );
}
