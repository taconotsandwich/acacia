use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_render3d::MeshVertexOverrideStore;

use crate::mesh_output::{
    cloth_mesh_output_sync_system, cloth_mesh_output_upload_system, ClothMeshGpuStore,
    ClothMeshOutput,
};
use crate::mesh_source::{cloth_geometry_system, ClothGeometryCache};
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
mod tests {
    use super::*;
    use acacia_app::App;
    use acacia_ecs::FixedTimestep;
    use glam::Vec3;

    use crate::cloth_data::{ClothData, ClothParticle};

    #[test]
    fn plugin_registers_cloth_component() {
        let mut app = App::new();
        app.add_plugin(ClothPlugin);

        // Verify we can add ClothData to an entity
        let entity = app.world.spawn();
        app.world.insert(entity, ClothData::default());

        let cloth = app.world.get::<ClothData>(entity);
        assert!(cloth.is_some(), "ClothData should be retrievable");
    }

    #[test]
    fn plugin_runs_cloth_solver_in_fixed_update() {
        let mut app = App::new();
        app.add_plugin(ClothPlugin);
        app.add_resource(FixedTimestep {
            fixed_delta_secs: 1.0 / 60.0,
            delta_secs: 1.0 / 60.0,
            ..FixedTimestep::new()
        });

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                solver_frequency: 1,
                use_gravity: true,
                gravity: Vec3::new(0.0, -9.81, 0.0),
                particles: vec![ClothParticle::new(Vec3::new(0.0, 1.0, 0.0), 1.0)],
                ..Default::default()
            },
        );

        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert!(cloth.particles[0].position.y < 1.0);
    }

    #[test]
    fn plugin_syncs_cloth_mesh_output_in_prerender() {
        let mut app = App::new();
        app.add_plugin(ClothPlugin);

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                use_gravity: false,
                particles: vec![ClothParticle::new(Vec3::new(2.0, 3.0, 4.0), 1.0)],
                ..Default::default()
            },
        );

        app.update();

        let output = app.world.get::<ClothMeshOutput>(entity).unwrap();
        assert_eq!(output.positions(), &[[2.0, 3.0, 4.0]]);
    }

    #[test]
    fn fixed_update_uses_fixed_timestep_delta() {
        let mut app = App::new();
        app.add_plugin(ClothPlugin);
        app.add_resource(FixedTimestep {
            fixed_delta_secs: 0.5,
            delta_secs: 0.5,
            ..FixedTimestep::new()
        });

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                solver_frequency: 1,
                use_gravity: false,
                external_acceleration: Vec3::new(0.0, -4.0, 0.0),
                particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );

        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert!((cloth.particles[0].velocity.y + 2.0).abs() < 1e-5);
        assert!((cloth.particles[0].position.y + 1.0).abs() < 1e-5);
    }
}
