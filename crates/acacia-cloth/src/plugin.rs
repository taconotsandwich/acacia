use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_render3d::MeshVertexOverrideStore;

use crate::mesh_output::{
    ClothMeshGpuStore, ClothMeshOutput, cloth_mesh_output_sync_system,
    cloth_mesh_output_upload_system,
};
use crate::mesh_source::{ClothGeometryCache, cloth_geometry_system};
use crate::simulation_plugin::ClothSimulationPlugin;

/// Plugin that registers the cloth simulation component with the ECS.
pub struct ClothPlugin;

impl Plugin for ClothPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugin(ClothSimulationPlugin);
        app.world
            .register_component::<ClothMeshOutput>("ClothMeshOutput");
        if app.world.get_resource::<ClothGeometryCache>().is_none() {
            app.add_resource(ClothGeometryCache::new());
        }
        // EarlyUpdate, so a cloth whose mesh has just arrived is populated
        // before the FixedUpdate solver reads it in the same frame.
        app.add_system(Phase::EarlyUpdate, cloth_geometry_system);
        if app.world.get_resource::<ClothMeshGpuStore>().is_none() {
            app.add_resource(ClothMeshGpuStore::new());
        }
        if app
            .world
            .get_resource::<MeshVertexOverrideStore>()
            .is_none()
        {
            app.add_resource(MeshVertexOverrideStore::new());
        }
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "ClothMeshOutputSync",
            cloth_mesh_output_sync_system,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "ClothMeshOutputUpload",
            cloth_mesh_output_upload_system,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "ClothMeshOutputSync",
            "ClothMeshOutputUpload",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "ClothMeshOutputUpload",
            "CollectDrawLists",
        );
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
