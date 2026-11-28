//! The meshes of a loaded model, read from their `MeshFilter3D`,
//! `MeshRenderer3D` and world transform for the editor's model tools.

use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_editor_host::model_meshes::{MODEL_MESH_READERS, ModelMesh, ModelMeshReader};
use acacia_render3d::{MeshFilter3D, MeshRenderer3D};

fn read(world: &World, entity: Entity) -> Result<Option<ModelMesh>, &'static str> {
    let Some(filter) = world.get::<MeshFilter3D>(entity) else {
        return Ok(None);
    };
    let renderer = world
        .get::<MeshRenderer3D>(entity)
        .ok_or("has no material renderer")?;
    let transform = world
        .get::<GlobalTransform3D>(entity)
        .ok_or("has no 3D transform")?;
    Ok(Some(ModelMesh {
        mesh: filter.mesh.id(),
        material: renderer.material.0,
        transform: *transform,
        casts_shadows: renderer.casts_shadows,
    }))
}

#[linkme::distributed_slice(MODEL_MESH_READERS)]
static MODEL_MESHES: ModelMeshReader = ModelMeshReader {
    package: "acacia-rendering3d",
    read,
};

#[cfg(test)]
#[path = "tests/model_meshes.rs"]
mod tests;
