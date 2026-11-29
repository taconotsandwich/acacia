//! The scene view picks, outlines and frames 2D and 3D nodes in either
//! mode, through the camera it draws from.

use super::super::drawing::OverlayMarks;
#[cfg(feature = "rendering2d-test-support")]
use super::canvas_picking::world_to_pixel;
use super::*;

/// A 64-pixel sprite at 100 pixels per unit: 0.64 units a side.
#[cfg(feature = "rendering2d-test-support")]
pub fn sprite_064() -> acacia_render2d::SpriteRenderer {
    acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
}

/// A cube node of side `size` centred at `position`.
#[cfg(feature = "rendering3d-test-support")]
pub fn spawn_cube_node(r: &mut ViewportRenderer, id: &str, position: Vec3, size: f32) -> Entity {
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

#[cfg(feature = "rendering2d-test-support")]
pub fn pick_at_world(r: &ViewportRenderer, world: Vec2) -> Option<String> {
    let pixel = world_to_pixel(r, world);
    r.pick_node_at(pixel.x, pixel.y)
}

/// The bounds, as (x0, y0, x1, y1), of what the selection outline paints.
pub fn selection_outline(r: &ViewportRenderer) -> Option<(i32, i32, i32, i32)> {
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
#[cfg(feature = "rendering2d-test-support")]
pub fn screen_bounds_2d(r: &ViewportRenderer, min: Vec2, max: Vec2) -> (i32, i32, i32, i32) {
    let a = world_to_pixel(r, min);
    let b = world_to_pixel(r, max);
    (
        a.x.min(b.x).round() as i32,
        a.y.min(b.y).round() as i32,
        a.x.max(b.x).round() as i32,
        a.y.max(b.y).round() as i32,
    )
}

pub fn assert_bounds_near(actual: Option<(i32, i32, i32, i32)>, expected: (i32, i32, i32, i32)) {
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

/// The 3D view frames a node from 2.5 times its bounding radius with a
/// 60-degree field of view, so it shows 2 * 2.5 * tan(30 degrees) radii of
/// height there. Framing in the 2D view shows the same.
pub fn framed_height(radius: f32) -> f32 {
    2.0 * 2.5 * radius * (std::f32::consts::FRAC_PI_6).tan()
}
