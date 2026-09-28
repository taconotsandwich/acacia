use acacia_app::{App, Plugin};
use acacia_ecs::{Active, FixedTimestep, Phase, Query, Res};
use acacia_node::NodeComponentRegistry;

use crate::cloth_data::ClothData;
use crate::collider_sync::cloth_collider_sync_system;
use crate::node_descriptor::register_cloth_descriptor;
use crate::solver::simulate;

const DEFAULT_CLOTH_FIXED_DT: f32 = 1.0 / 60.0;

/// Set the collider resolution runs in, ahead of [`CLOTH_SOLVE_SET`].
const CLOTH_COLLIDER_SYNC_SET: &str = "ClothColliderSync";
/// Set the solver runs in, after the resolved collider set is current.
const CLOTH_SOLVE_SET: &str = "ClothSolve";

/// Advance authoritative cloth state without requiring mesh or GPU output.
pub fn cloth_fixed_update_system(
    mut cloths: Query<'_, &'static mut ClothData, Active>,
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
        app.world
            .register_enableable_component::<ClothData>("Cloth");
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_cloth_descriptor(registry);
        }
        // The resolution has to land before the contact stage reads it, or a
        // cloth would always be colliding with last tick's collider set.
        app.schedule.add_exclusive_system_to_set(
            Phase::FixedUpdate,
            CLOTH_COLLIDER_SYNC_SET,
            cloth_collider_sync_system,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            CLOTH_SOLVE_SET,
            cloth_fixed_update_system,
        );
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            CLOTH_COLLIDER_SYNC_SET,
            CLOTH_SOLVE_SET,
        );
    }
}

#[cfg(test)]
#[path = "tests/simulation_plugin/mod.rs"]
mod tests;
