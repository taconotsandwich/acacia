//! The meshes of a loaded model, read from their `MeshFilter`,
//! `MeshRenderer` and world transform for the editor's model tools.

use acacia_core::Entity;
use acacia_ecs::{World, WorldTransform3D};
use acacia_editor_host::model_meshes::{ModelMesh, ModelMeshReader};
use acacia_render3d::{MeshFilter, MeshRenderer};

fn read(world: &World, entity: Entity) -> Result<Option<ModelMesh>, &'static str> {
    let Some(filter) = world.get::<MeshFilter>(entity) else {
        return Ok(None);
    };
    let renderer = world.get::<MeshRenderer>(entity).ok_or("has no material renderer")?;
    let transform = world.get::<WorldTransform3D>(entity).ok_or("has no 3D transform")?;
    Ok(Some(ModelMesh {
        mesh: acacia_render3d::engine::mesh_filter_handle(&filter).id(),
        material: renderer.material().id(),
        transform: *transform,
        shadow_casting_mode: renderer.shadow_casting_mode(),
    }))
}

const MODEL_MESHES: ModelMeshReader = ModelMeshReader {
    package: "acacia-rendering3d",
    read,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(MODEL_MESHES);
}

#[cfg(test)]
#[path = "tests/model_meshes.rs"]
mod tests;
