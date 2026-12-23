//! 2D physics joint configuration matching the 3D joint model where meaningful in 2D.

use acacia_physics_core::{Joint, JointMotor};
use glam::Vec2;
use serde::{Deserialize, Serialize};

pub type Joint2D = Joint<Vec2, JointKind2D>;

/// What a [`Joint2D`] constrains between its two bodies. Mirrors the 3D
/// `JointKind3D` minus `Spherical`, which is not meaningful in 2D.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum JointKind2D {
    /// Locks all relative translation and rotation between two bodies.
    #[default]
    Fixed,
    /// A hinge: bodies are pinned at the anchors and may rotate freely about
    /// the implicit Z axis. Optional angular limits and an optional motor that
    /// drives the relative angle.
    Revolute {
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor>,
    },
    /// A slider: bodies translate along `axis` (in body-local space) and
    /// rotation is locked. Optional linear limits and an optional motor.
    Prismatic {
        axis: Vec2,
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor>,
    },
    /// A maximum-distance constraint: enforces `distance <= max_distance` but
    /// allows free motion within that radius.
    Distance { max_distance: f32 },
    /// A damped spring between two anchors with a configurable rest length.
    Spring {
        rest_length: f32,
        stiffness: f32,
        damping: f32,
    },
}

#[cfg(test)]
#[path = "../tests/components/joint/mod.rs"]
mod tests;
