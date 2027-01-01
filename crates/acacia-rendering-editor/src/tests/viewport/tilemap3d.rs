use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{Asset, Vector3};
use acacia_render3d::StaticInstanceBatches;
use acacia_tilemap3d::{CellOrientation, TileCell3D, Tilemap3D, Tileset3D};
use glam::IVec3;

/// A one-tile tileset whose only part draws `mesh` with `material`, as the
/// acaciadata importer bakes it.
pub fn tileset_artifact(mesh: AssetId, material: AssetId) -> Vec<u8> {
    let source = format!(
        "type = \"{}\"\n\n[[tiles]]\nid = 1\n\n[[tiles.parts]]\nmesh = \"{mesh}\"\nmaterial = \"{material}\"\n",
        Tileset3D::TYPE_NAME
    );
    let value = toml::from_str::<acacia_binary::Value>(&source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

/// Every batch the world queued or drew, as (mesh, instance count).
pub fn batches(renderer: &ViewportRenderer) -> Vec<(AssetId, u32)> {
    renderer
        .app
        .world
        .resource::<StaticInstanceBatches>()
        .batches()
        .map(|batch| (batch.mesh.id(), batch.range.count))
        .collect()
}

/// A Tilemap3D node of 0.2-unit cells painted at `cells`. Its cell (0, 0, 0)
/// is centred on the origin, where the default editor camera's centre ray
/// meets the world.
pub fn spawn_tilemap3d_node(r: &mut ViewportRenderer, cells: &[IVec3]) -> Entity {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vector3::splat(0.2)).unwrap();
    for &cell in cells {
        tilemap
            .set_tile(cell.to_script(), TileCell3D::new(1, CellOrientation::IDENTITY))
            .unwrap();
    }
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, tilemap);
    r.app.world.add_component(entity, at(Vec3::splat(-0.1)));
    r.entity_to_node.insert(entity, "tilemap".to_string());
    entity
}
