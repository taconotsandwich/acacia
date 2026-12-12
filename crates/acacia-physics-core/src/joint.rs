//! Shared joint motor configuration, generic [`Joint`] component, and break evaluation.

use acacia_core::Entity;
use acacia_ecs::component::{Component, ComponentClone, EnableableComponent, MapEntities};
use serde::{Deserialize, Serialize};

use crate::math::PhysicsVector;

/// Motor parameters attached to motorized joint axes or degrees of freedom.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JointMotor {
    pub target_velocity: f32,
    pub target_position: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub max_force: f32,
}

impl Default for JointMotor {
    fn default() -> Self {
        Self {
            target_velocity: 0.0,
            target_position: 0.0,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
        }
    }
}

/// ECS joint component connecting `body_a` and `body_b` with dimension-specific `J`.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint<V: PhysicsVector, J> {
    pub body_a: Entity,
    pub body_b: Entity,
    pub joint_type: J,
    pub anchor_a: V,
    pub anchor_b: V,
    pub break_force: Option<f32>,
    pub break_torque: Option<f32>,
    pub enable_collision: bool,
    /// Marked `true` once force or torque exceeds the break threshold; the
    /// constraint is removed while the entity remains alive for event readers.
    pub broken: bool,
}

impl<V: PhysicsVector, J: Clone + Send + Sync + 'static> Component for Joint<V, J> {
    const ENABLEABLE: bool = true;

    const CLONE: ComponentClone<Self> = ComponentClone::copy_mapping_entities();

    fn name() -> &'static str {
        V::JOINT_NAME
    }
}

impl<V: PhysicsVector, J: Clone + Send + Sync + 'static> EnableableComponent for Joint<V, J> {}

/// A clone that copies both bodies joins the copies; a body outside the
/// clone stays joined.
impl<V: PhysicsVector, J> MapEntities for Joint<V, J> {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.body_a.map_entities(map);
        self.body_b.map_entities(map);
    }
}

/// Whether a joint's current `(force_mag, torque_mag)` exceeds either configured break limit.
pub fn evaluate_joint_break(
    break_force: Option<f32>,
    break_torque: Option<f32>,
    force_mag: f32,
    torque_mag: f32,
) -> bool {
    break_force.is_some_and(|bf| force_mag > bf) || break_torque.is_some_and(|bt| torque_mag > bt)
}
