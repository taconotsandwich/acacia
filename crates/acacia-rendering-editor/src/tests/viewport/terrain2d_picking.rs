use acacia_terrain::terrain2d::{ShapeMeshCache, Terrain2D, rebuild_terrain_2d_mesh_system};

use super::canvas_picking::world_to_pixel;
use super::*;

pub fn loaded<T: acacia_core::Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

/// Spawn a Terrain2D node at `transform`, build its mesh and register it for
/// picking.
pub fn spawn_terrain_node(r: &mut ViewportRenderer, id: &str, transform: WorldTransform2D, terrain: Terrain2D) {
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, transform);
    r.app.world.add_component(entity, terrain);
    r.entity_to_node.insert(entity, id.to_string());
    rebuild_terrain_2d_mesh_system(&mut r.app.world);
    assert!(
        r.app
            .world
            .get_component::<ShapeMeshCache>(entity)
            .is_some_and(|cache| !cache.mesh.is_empty()),
        "the Terrain2D mesh should be built"
    );
}

pub fn pick_at(r: &ViewportRenderer, world: Vec2) -> Option<String> {
    let pixel = world_to_pixel(r, world);
    r.pick_node_at(pixel.x, pixel.y)
}
