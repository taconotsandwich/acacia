//! `Joint2D` component family. Mirrors
//! `crates/acacia-physics3d/src/components/joint.rs` for the 2D world.
//!
//! Differences from 3D:
//! - No `JointAxesMask` / `JointType3D::Generic` / `JointType3D::Spherical` —
//!   2D has only one rotational degree of freedom, so the Generic free-axis
//!   matrix and the spherical (swing/twist) variant don't apply.
//! - `Revolute` has no `axis` parameter — 2D revolute pins two bodies around a
//!   point and rotates around the implicit Z axis.
//! - `Prismatic` keeps an `axis: Vec2` (a normalized direction in 2D space).
//! - Anchors are `Vec2`, not `Vec3`.
//!
//! Like the 3D component, `Joint2D` does NOT implement Serialize/Deserialize
//! because `Entity` is a runtime handle. Persistent worlds need to map entity
//! IDs through a stable-ID layer at save time.

use acacia_core::Entity;
use acacia_ecs::Component;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Motor configuration for a 2D joint. Mirrors `JointMotor` (3D) — same field
/// set, same defaults. Stiffness / damping drive a spring-like model toward
/// `target_position`; `target_velocity` is a velocity target for a damped
/// driver; `max_force` caps the impulse the motor can apply per step.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JointMotor2D {
    pub target_velocity: f32,
    pub target_position: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub max_force: f32,
}

impl Default for JointMotor2D {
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

/// 2D joint shape + per-variant configuration. Mirrors the 3D `JointType3D` minus
/// `Spherical` and `Generic` (not meaningful in 2D).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum JointType2D {
    /// Locks all relative translation and rotation between two bodies.
    #[default]
    Fixed,
    /// A hinge: bodies are pinned at the anchors and may rotate freely about
    /// the implicit Z axis. Optional angular limits and an optional motor that
    /// drives the relative angle.
    Revolute {
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor2D>,
    },
    /// A slider: bodies translate along `axis` (in body-local space) and
    /// rotation is locked. Optional linear limits and an optional motor.
    Prismatic {
        axis: Vec2,
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor2D>,
    },
    /// A maximum-distance constraint: enforces `distance ≤ max_distance` but
    /// allows free motion within that radius. (Rapier's `RopeJoint`.)
    Distance { max_distance: f32 },
    /// A damped spring between two anchors with a configurable rest length.
    Spring {
        rest_length: f32,
        stiffness: f32,
        damping: f32,
    },
}

/// A 2D physics joint connecting two rigid bodies.
///
/// `Entity` is not `Serialize`/`Deserialize`-able so neither is `Joint2D`;
/// serialization should be done at a higher level by converting `body_a` /
/// `body_b` to stable IDs.
#[derive(Debug, Clone, PartialEq, Component)]
pub struct Joint2D {
    pub body_a: Entity,
    pub body_b: Entity,
    pub joint_type: JointType2D,
    pub anchor_a: Vec2,
    pub anchor_b: Vec2,
    pub break_force: Option<f32>,
    pub break_torque: Option<f32>,
    pub enable_collision: bool,
    /// Set to `true` when the joint has exceeded its break threshold. A broken
    /// joint's rapier constraint has been removed but the entity remains alive
    /// so listeners can observe it post-break.
    pub broken: bool,
}

#[cfg(test)]
#[path = "../tests/components/joint/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for Joint2D {}
