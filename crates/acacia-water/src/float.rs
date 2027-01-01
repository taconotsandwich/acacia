//! What the water does to the rigid bodies in it.

use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Active, FixedTimestep, Query, Res, ResMut};
use acacia_physics3d::{ForceBuffer3D, PhysicsSettings3D, PhysicsWorld3D};

use crate::{Buoyancy, FloatingBody, Water};

/// The set the water pushes bodies in, in the fixed update: after the
/// water has moved and the bodies have been synced, before the physics
/// step that moves them.
pub const BUOYANCY_SET: &str = "Buoyancy";

/// The 3D physics plugin's sets the pushes fall between.
pub(crate) const PHYSICS_SYNC_SET: &str = "PhysicsSync3D";
pub(crate) const PHYSICS_STEP_SET: &str = "PhysicsStep3D";

/// Push every body with a [`Buoyancy`] by the water it sits in, for the
/// fixed step about to run.
///
/// Each column supplies its mean force over this fixed step through
/// the physics force buffer. A world without 3D physics floats nothing.
pub fn float_bodies(
    floating: Query<'_, (Entity, &Buoyancy), Active>,
    water: Res<'_, Water>,
    physics: Option<Res<'_, PhysicsWorld3D>>,
    config: Option<Res<'_, PhysicsSettings3D>>,
    fixed: Option<Res<'_, FixedTimestep>>,
    forces: Option<ResMut<'_, ForceBuffer3D>>,
) {
    let (Some(physics), Some(config), Some(mut forces)) = (physics, config, forces) else {
        return;
    };
    if water.is_empty() {
        return;
    }
    let dt = fixed.map_or(config.fixed_timestep, |fixed| fixed.fixed_delta_secs);
    if !dt.is_finite() || dt <= 0.0 {
        return;
    }
    for (entity, buoyancy) in floating.iter() {
        let Some(body) = floating_body(&physics, entity) else {
            continue;
        };
        for push in crate::engine::buoyancy_pushes(buoyancy, &body, &water, config.gravity.to_glam(), dt) {
            forces.add_force_at_point(entity, (push.impulse / dt).to_script(), push.point.to_script());
        }
    }
}

fn floating_body(physics: &PhysicsWorld3D, entity: Entity) -> Option<FloatingBody> {
    let (position, rotation) = physics.body_pose(entity)?;
    Some(FloatingBody {
        position: position.to_glam(),
        rotation: rotation.to_glam(),
        center_of_mass: physics.center_of_mass(entity)?.to_glam(),
        velocity: physics.linear_velocity(entity)?.to_glam(),
        angular_velocity: physics.angular_velocity(entity)?.to_glam(),
        mass: physics.mass(entity)?,
    })
}

#[cfg(test)]
#[path = "tests/float/mod.rs"]
mod tests;
