use acacia_app::{App, Plugin};
use acacia_ecs::{FixedTimestep, Phase, Query, Res};
use acacia_node::NodeComponentRegistry;

use crate::cloth_data::ClothData;
use crate::node_descriptor::register_cloth_descriptor;
use crate::solver::simulate;

const DEFAULT_CLOTH_FIXED_DT: f32 = 1.0 / 60.0;

/// Advance authoritative cloth state without requiring mesh or GPU output.
pub fn cloth_fixed_update_system(
    mut cloths: Query<'_, &'static mut ClothData>,
    fixed_timestep: Option<Res<'_, FixedTimestep>>,
) {
    let dt = fixed_timestep
        .as_ref()
        .map(|fixed| fixed.fixed_delta_secs)
        .unwrap_or(DEFAULT_CLOTH_FIXED_DT)
        .max(0.0);
    if dt <= f32::EPSILON {
        return;
    }

    cloths.each_mut(|cloth| simulate(cloth, dt));
}

/// Data registration and fixed-step simulation shared by clients and
/// dedicated servers. Rendering is layered on by `ClothPlugin`.
///
/// Generating particles from a cloth's authored mesh is layered on there too:
/// the `Mesh` asset pulls acacia-gpu behind it, so a build that selects only
/// this tier keeps its cloths at whatever particles were authored or scripted
/// onto them.
pub struct ClothSimulationPlugin;

impl Plugin for ClothSimulationPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<ClothData>("Cloth3D");
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_cloth_descriptor(registry);
        }
        app.add_system(Phase::FixedUpdate, cloth_fixed_update_system);
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::cloth_data::ClothParticle;

    #[test]
    fn simulation_plugin_runs_without_render_resources() {
        let mut app = App::new();
        app.add_plugin(ClothSimulationPlugin);
        app.add_resource(FixedTimestep {
            fixed_delta_secs: 1.0 / 60.0,
            delta_secs: 1.0 / 60.0,
            ..FixedTimestep::new()
        });

        let entity = app.world.spawn();
        let mut cloth = ClothData::default();
        cloth.particles.push(ClothParticle::new(Vec3::ZERO, 1.0));
        app.world.insert(entity, cloth);

        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert!(cloth.particles[0].position.y < 0.0);
    }
}
