use acacia_render2d::{Rect2, Sprite};
use acacia_terrain::terrain2d::{
    rebuild_terrain2d_mesh_system, ShapeAngleRange, ShapeFill, ShapeMeshCache, ShapePoint,
    ShapeProfile, Terrain2D,
};

use super::*;

fn loaded<T: acacia_core::Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(value));
    handle
}

/// Spawn a Terrain2D node at `transform`, build its mesh and register it for
/// picking.
fn spawn_terrain_node(
    r: &mut ViewportRenderer,
    id: &str,
    transform: GlobalTransform2D,
    terrain: Terrain2D,
) {
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, transform);
    r.app.world.add_component(entity, terrain);
    r.entity_to_node.insert(entity, id.to_string());
    rebuild_terrain2d_mesh_system(&mut r.app.world);
    assert!(
        r.app
            .world
            .get_component::<ShapeMeshCache>(entity)
            .is_some_and(|cache| !cache.mesh.is_empty()),
        "the Terrain2D mesh should be built"
    );
}

fn pick_at(r: &ViewportRenderer, world: Vec2) -> Option<String> {
    let pixel = world_to_pixel(r, world);
    r.pick_node_at(pixel.x, pixel.y)
}

#[test]
fn clicking_inside_a_terrain2d_fill_selects_its_node() {
    let mut r = ViewportRenderer::new_without_gpu(256, 256);
    let mut terrain = Terrain2D::default();
    terrain.profile = loaded(ShapeProfile {
        fill: ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        ..ShapeProfile::default()
    });
    // A right triangle, whose bounds hold points its fill does not.
    terrain
        .set_points(&[
            ShapePoint::linear(Vec2::ZERO),
            ShapePoint::linear(Vec2::X),
            ShapePoint::linear(Vec2::Y),
        ])
        .unwrap();
    let transform = GlobalTransform2D {
        position: Vec2::new(0.5, 0.0),
        rotation: 0.0,
        scale: Vec2::splat(2.0),
    };
    spawn_terrain_node(&mut r, "terrain", transform, terrain);
    r.configure_editor_camera_2d();

    // Local (0.25, 0.25) and (0.75, 0.75), placed by the node transform.
    assert_eq!(pick_at(&r, Vec2::new(1.0, 0.5)).as_deref(), Some("terrain"));
    assert_eq!(pick_at(&r, Vec2::new(2.0, 1.5)), None);
}

#[test]
fn clicking_an_open_terrain2d_edge_selects_it() {
    let mut r = ViewportRenderer::new_without_gpu(256, 256);
    // A 100 x 50 texel edge sprite at 100 texels per unit draws a band
    // 0.5 units tall, centred on the line.
    let edge = Sprite::from_atlas(
        loaded_atlas_2d(),
        Rect2::new(Vec2::ZERO, Vec2::new(100.0, 50.0)),
        Vec2::splat(0.5),
        100.0,
    );
    let mut terrain = Terrain2D::default();
    terrain.profile = loaded(ShapeProfile {
        angle_ranges: vec![ShapeAngleRange {
            start: -45.0,
            end: 45.0,
            order: 0,
            sprites: vec![loaded(edge)],
        }],
        ..ShapeProfile::default()
    });
    terrain.is_open_ended = true;
    terrain
        .set_points(&[
            ShapePoint::linear(Vec2::new(-1.0, 0.0)),
            ShapePoint::linear(Vec2::new(1.0, 0.0)),
        ])
        .unwrap();
    let transform = GlobalTransform2D {
        position: Vec2::ZERO,
        rotation: 0.0,
        scale: Vec2::ONE,
    };
    spawn_terrain_node(&mut r, "ground", transform, terrain);
    r.configure_editor_camera_2d();

    assert_eq!(pick_at(&r, Vec2::new(0.0, 0.1)).as_deref(), Some("ground"));
    assert_eq!(pick_at(&r, Vec2::new(0.0, 0.5)), None);
}
