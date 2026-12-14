//! The scene view picks, outlines and frames 2D and 3D nodes in either
//! mode, through the camera it draws from.

use super::super::drawing::project_world_point;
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

/// The screen bounds, as (x0, y0, x1, y1), of the shapes the selection
/// outline rings, through the camera the scene view draws its 3D world
/// from.
pub fn selection_outline(r: &ViewportRenderer) -> Option<(i32, i32, i32, i32)> {
    let view_proj = r.editor_view_projection_3d();
    r.selection_outline()
        .shapes
        .iter()
        .flat_map(|shape| shape.triangles.iter().flatten())
        .filter_map(|&corner| {
            project_world_point(
                Vec3::from_array(corner),
                view_proj,
                r.width.max(1) as f32,
                r.height.max(1) as f32,
            )
        })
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

#[test]
fn framing_picking_drop_and_screen_projection_cover_bounds_and_misses() {
    use acacia_editor_host::world_view::WorldView;
    use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewExtension};

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer, None, 0);
    assert!(!renderer.frame_node("missing"));
    assert_eq!(renderer.ui_document_element_at_normalized([0.5, 0.5]), None);

    let projected = renderer.screen_point([0.0, 0.0, 0.0]).unwrap();
    assert_ne!(projected, [1, 0]);
    assert!((projected[0] - 32).abs() <= 2 && (projected[1] - 32).abs() <= 2);
    assert_eq!(
        <ViewportRenderer as WorldView>::screen_point(&renderer, [0.0, 0.0, 0.0]),
        Some(projected)
    );

    let drop_pos = renderer.drop_position_at(32.0, 32.0);
    assert!(drop_pos[1].abs() < 1e-4, "{drop_pos:?}");
    assert_eq!(
        <ViewportRenderer as WorldView>::drop_position_at(&renderer, 32.0, 32.0),
        drop_pos
    );
    // Offset cursor so ray hits y=0 away from [0, 0, 0], ensuring `t = -origin.y / dir.y` != `0`.
    let off_center_drop = renderer.drop_position_at(48.0, 24.0);
    assert!(off_center_drop[1].abs() < 1e-4, "{off_center_drop:?}");
    assert_eq!(
        <ViewportRenderer as WorldView>::drop_position_at(&renderer, 48.0, 24.0),
        off_center_drop
    );
    assert!(
        off_center_drop[0].abs() > 0.05 || off_center_drop[2].abs() > 0.05,
        "{off_center_drop:?}"
    );

    // Empty 3D node (no mesh or sprite) frames its own world position, not the origin.
    gizmo::node_at(&mut renderer, "empty", Vec3::new(5.0, 6.0, 7.0));
    assert!(renderer.frame_node("empty"));
    assert!((renderer.editor_camera.target() - Vec3::new(5.0, 6.0, 7.0)).length() < 1e-3);

    install_test_view_3d(&mut renderer, Some((Vec3::splat(-5.0), Vec3::splat(5.0))), 0);
    gizmo::node_at(&mut renderer, "big-cube", Vec3::ZERO);
    assert!(renderer.frame_node("big-cube"));
    assert!(renderer.editor_camera.eye().length() > 15.0);

    // Reset camera so center ray hits z = 0 closer than back_t = 100.0.
    renderer.editor_camera = crate::viewport::camera::EditorCamera::default();
    struct SpriteVsMeshPick {
        front: Entity,
        back: Entity,
    }
    impl WorldViewExtension for SpriteVsMeshPick {
        fn sprite_at(&self, _context: &WorldViewContext<'_>, _point: Vec2) -> Option<Entity> {
            Some(self.front)
        }
        fn pick_ray(&self, _context: &WorldViewContext<'_>, _origin: Vec3, _direction: Vec3) -> Option<(f32, Entity)> {
            Some((100.0, self.back))
        }
    }
    let front = renderer.app.world.spawn();
    let back = renderer.app.world.spawn();
    renderer.entity_to_node.insert(front, "front-sprite".into());
    renderer.entity_to_node.insert(back, "back-mesh".into());
    renderer.extensions.push(Box::new(SpriteVsMeshPick { front, back }));
    assert_eq!(renderer.pick_node_at(32.0, 32.0).as_deref(), Some("front-sprite"));
    assert_eq!(
        renderer.pick_sprite_on_plane(Vec3::ZERO, Vec3::NEG_Z),
        Some((0.0, front))
    );
    assert_eq!(
        renderer.pick_sprite_on_plane(Vec3::new(0.0, 0.0, -1.0), Vec3::NEG_Z),
        None
    );
}
