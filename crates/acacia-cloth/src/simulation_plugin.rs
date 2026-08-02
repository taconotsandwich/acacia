use acacia_app::{App, Plugin};
use acacia_ecs::{FixedTimestep, Phase, Query, Res};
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
mod tests {
    use acacia_ecs::GlobalTransform3D;
    use glam::Vec3;

    use super::*;
    use crate::cloth_data::{ClothParticle, ClothSphereCollider};

    fn ticking_app() -> App {
        let mut app = App::new();
        app.add_plugin(ClothSimulationPlugin);
        app.add_resource(FixedTimestep {
            fixed_delta_secs: 1.0 / 60.0,
            delta_secs: 1.0 / 60.0,
            ..FixedTimestep::new()
        });
        app
    }

    fn at(app: &mut App, entity: acacia_core::Entity, height: f32) {
        app.world.insert(
            entity,
            GlobalTransform3D {
                position: Vec3::new(0.0, height, 0.0),
                ..GlobalTransform3D::identity()
            },
        );
    }

    /// One particle dropped down a referenced sphere's axis: it comes to rest
    /// exactly the radius above the sphere's center, so the height reads the
    /// collider's world placement directly.
    fn dropped_onto(app: &mut App, cloth: acacia_core::Entity, ticks: usize) -> f32 {
        for _ in 0..ticks {
            app.update();
        }
        app.world.get::<ClothData>(cloth).unwrap().particles[0]
            .position
            .y
    }

    fn cloth_over(body: acacia_core::Entity) -> ClothData {
        ClothData {
            solver_frequency: 10,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            particles: vec![ClothParticle::new(Vec3::new(0.0, 3.0, 0.0), 1.0)],
            sphere_colliders: vec![ClothSphereCollider {
                entity: body,
                center: Vec3::ZERO,
                radius: 1.0,
            }],
            ..Default::default()
        }
    }

    /// The defect: a collider used to keep whatever world position it was
    /// pushed at, so a body that walked away left its collider behind. The
    /// cloth now rides the body it is skinned against, and comes to rest on
    /// the surface where that body currently stands.
    #[test]
    fn a_resting_cloth_follows_the_collider_entity_that_carries_it() {
        let mut app = ticking_app();
        let body = app.world.spawn();
        at(&mut app, body, 0.0);
        let cloth = app.world.spawn();
        app.world.insert(cloth, cloth_over(body));

        assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

        at(&mut app, body, -1.0);

        assert_eq!(dropped_onto(&mut app, cloth, 180), 0.0);
    }

    /// The same tracking read from the other side: a body that rises into a
    /// resting cloth pushes it out of the shape on the very next tick instead
    /// of leaving it buried inside the collider's new position.
    #[test]
    fn a_rising_collider_entity_pushes_the_cloth_it_carries() {
        let mut app = ticking_app();
        let body = app.world.spawn();
        at(&mut app, body, 0.0);
        let cloth = app.world.spawn();
        app.world.insert(cloth, cloth_over(body));

        assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

        at(&mut app, body, 0.5);

        let height = dropped_onto(&mut app, cloth, 1);
        assert!(
            height >= 1.5,
            "a cloth the collider rose into must end up outside it, y = {height}"
        );
    }

    #[test]
    fn a_despawned_collider_entity_stops_holding_the_cloth_up() {
        let mut app = ticking_app();
        let body = app.world.spawn();
        at(&mut app, body, 0.0);
        let cloth = app.world.spawn();
        app.world.insert(cloth, cloth_over(body));

        assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

        app.world.despawn(body);

        assert!(
            dropped_onto(&mut app, cloth, 120) < -1.0,
            "a cloth held up by a collider whose entity is gone must fall"
        );
    }

    #[test]
    fn a_removed_reference_stops_holding_the_cloth_up() {
        let mut app = ticking_app();
        let body = app.world.spawn();
        at(&mut app, body, 0.0);
        let cloth = app.world.spawn();
        app.world.insert(cloth, cloth_over(body));

        assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

        app.world
            .get_mut::<ClothData>(cloth)
            .unwrap()
            .sphere_colliders
            .clear();

        assert!(
            dropped_onto(&mut app, cloth, 120) < -1.0,
            "a cloth whose collider reference was removed must fall"
        );
    }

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
