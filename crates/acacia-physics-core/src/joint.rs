//! Shared joint motor configuration, generic [`Joint`] component, and break evaluation.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ecs::component::{Component, ComponentClone, EnableableComponent, MapEntities};
use serde::{Deserialize, Serialize};

use crate::engine::{self, CheckJointKind};
use crate::joint_serde;
use crate::math::PhysicsVector;

/// Why a `Joint2D` or `Joint3D` setter or script call was refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum JointError {
    /// The named field of the joint kind is out of its range.
    #[error("the joint kind is refused: {0}")]
    InvalidKind(&'static str),
    /// The named anchor has a component that is NaN or infinite.
    #[error("{0} must contain only finite values")]
    InvalidAnchor(&'static str),
    #[error("break_force must be finite and non-negative, got {0}")]
    InvalidBreakForce(f32),
    #[error("break_torque must be finite and non-negative, got {0}")]
    InvalidBreakTorque(f32),
    /// The node is dead or has no joint.
    #[error("the node is dead or has no joint")]
    MissingJoint,
}

/// Motor parameters attached to motorized joint axes or degrees of freedom.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct JointMotor {
    #[serde(deserialize_with = "joint_serde::finite")]
    pub target_velocity: f32,
    #[serde(deserialize_with = "joint_serde::finite")]
    pub target_position: f32,
    #[serde(deserialize_with = "joint_serde::non_negative")]
    pub stiffness: f32,
    #[serde(deserialize_with = "joint_serde::non_negative")]
    pub damping: f32,
    #[serde(deserialize_with = "joint_serde::non_negative")]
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

impl JointMotor {
    /// This motor with the target velocity `target_velocity`.
    #[must_use]
    pub fn with_target_velocity(mut self, target_velocity: f32) -> Self {
        self.target_velocity = target_velocity;
        self
    }

    /// This motor with the target position `target_position`.
    #[must_use]
    pub fn with_target_position(mut self, target_position: f32) -> Self {
        self.target_position = target_position;
        self
    }

    /// This motor with the spring stiffness `stiffness`.
    #[must_use]
    pub fn with_stiffness(mut self, stiffness: f32) -> Self {
        self.stiffness = stiffness;
        self
    }

    /// This motor with the spring damping `damping`.
    #[must_use]
    pub fn with_damping(mut self, damping: f32) -> Self {
        self.damping = damping;
        self
    }

    /// This motor with the largest force `max_force`.
    #[must_use]
    pub fn with_max_force(mut self, max_force: f32) -> Self {
        self.max_force = max_force;
        self
    }

    /// Whether every field is in its range: finite targets, and a finite,
    /// non-negative stiffness, damping and force.
    pub(crate) fn is_valid(&self) -> bool {
        self.target_velocity.is_finite()
            && self.target_position.is_finite()
            && [self.stiffness, self.damping, self.max_force]
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
    }
}

/// ECS joint component connecting `body_a` and `body_b` with the
/// dimension-specific joint kind `J`.
///
/// Serde carries the joint's settings. Both bodies serialize as blank node
/// ids and deserialize as no body: the dimension crate's node descriptor
/// resolves them against the world.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    default,
    bound(
        serialize = "V: Serialize, J: Serialize",
        deserialize = "V: Deserialize<'de>, J: Deserialize<'de> + Default"
    )
)]
pub struct Joint<V: PhysicsVector, J> {
    #[serde(serialize_with = "joint_serde::serialize_body", skip_deserializing)]
    body_a: Entity,
    #[serde(serialize_with = "joint_serde::serialize_body", skip_deserializing)]
    body_b: Entity,
    #[serde(flatten, deserialize_with = "joint_serde::kind")]
    kind: J,
    #[serde(deserialize_with = "joint_serde::anchor")]
    anchor_a: V,
    #[serde(deserialize_with = "joint_serde::anchor")]
    anchor_b: V,
    #[serde(deserialize_with = "joint_serde::optional_non_negative")]
    break_force: Option<f32>,
    #[serde(deserialize_with = "joint_serde::optional_non_negative")]
    break_torque: Option<f32>,
    enable_collision: bool,
    /// `true` once force or torque exceeded a break limit; the constraint is
    /// removed while the entity remains alive for event readers.
    #[serde(skip)]
    pub(crate) broken: bool,
}

impl<V: PhysicsVector, J: Default> Default for Joint<V, J> {
    fn default() -> Self {
        Self {
            body_a: Entity::PLACEHOLDER,
            body_b: Entity::PLACEHOLDER,
            kind: J::default(),
            anchor_a: V::ZERO,
            anchor_b: V::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        }
    }
}

impl<V: PhysicsVector, J: CheckJointKind> Joint<V, J> {
    pub fn set_kind(&mut self, value: J) -> Result<(), JointError> {
        value.check_kind()?;
        self.kind = value;
        Ok(())
    }

    pub fn with_kind(mut self, value: J) -> Result<Self, JointError> {
        self.set_kind(value)?;
        Ok(self)
    }
}

impl<V: PhysicsVector, J> Joint<V, J> {
    pub fn body_a(&self) -> Entity {
        self.body_a
    }

    pub fn set_body_a(&mut self, value: Entity) {
        self.body_a = value;
    }

    pub fn with_body_a(mut self, value: Entity) -> Self {
        self.body_a = value;
        self
    }

    pub fn body_b(&self) -> Entity {
        self.body_b
    }

    pub fn set_body_b(&mut self, value: Entity) {
        self.body_b = value;
    }

    pub fn with_body_b(mut self, value: Entity) -> Self {
        self.body_b = value;
        self
    }

    pub fn kind(&self) -> &J {
        &self.kind
    }

    pub fn anchor_a(&self) -> V {
        self.anchor_a
    }

    pub fn set_anchor_a(&mut self, value: V) -> Result<(), JointError> {
        self.anchor_a = engine::check_anchor("anchor_a", value)?;
        Ok(())
    }

    pub fn with_anchor_a(mut self, value: V) -> Result<Self, JointError> {
        self.set_anchor_a(value)?;
        Ok(self)
    }

    pub fn anchor_b(&self) -> V {
        self.anchor_b
    }

    pub fn set_anchor_b(&mut self, value: V) -> Result<(), JointError> {
        self.anchor_b = engine::check_anchor("anchor_b", value)?;
        Ok(())
    }

    pub fn with_anchor_b(mut self, value: V) -> Result<Self, JointError> {
        self.set_anchor_b(value)?;
        Ok(self)
    }

    pub fn break_force(&self) -> Option<f32> {
        self.break_force
    }

    pub fn set_break_force(&mut self, value: Option<f32>) -> Result<(), JointError> {
        self.break_force = engine::check_break_force(value)?;
        Ok(())
    }

    pub fn with_break_force(mut self, value: Option<f32>) -> Result<Self, JointError> {
        self.set_break_force(value)?;
        Ok(self)
    }

    pub fn break_torque(&self) -> Option<f32> {
        self.break_torque
    }

    pub fn set_break_torque(&mut self, value: Option<f32>) -> Result<(), JointError> {
        self.break_torque = engine::check_break_torque(value)?;
        Ok(())
    }

    pub fn with_break_torque(mut self, value: Option<f32>) -> Result<Self, JointError> {
        self.set_break_torque(value)?;
        Ok(self)
    }

    pub fn enable_collision(&self) -> bool {
        self.enable_collision
    }

    pub fn set_enable_collision(&mut self, value: bool) {
        self.enable_collision = value;
    }

    pub fn with_enable_collision(mut self, value: bool) -> Self {
        self.enable_collision = value;
        self
    }

    /// Whether force or torque exceeded a break limit. Only the physics step
    /// breaks a joint, through [`crate::engine::break_joint`].
    pub fn broken(&self) -> bool {
        self.broken
    }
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
