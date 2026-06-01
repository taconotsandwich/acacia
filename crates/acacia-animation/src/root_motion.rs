use acacia_derive::Component;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// RootMotionDelta
// ---------------------------------------------------------------------------

/// Per-frame root motion output, written by the animation system.
///
/// Contains the incremental translation and rotation extracted from the root
/// bone's animation track for the current frame. Consumers (transform
/// application, physics, or game scripts) read this to move the entity.
#[derive(Debug, Clone, Copy, Component, Serialize, Deserialize)]
pub struct RootMotionDelta {
    pub translation: Vec3,
    pub rotation: Quat,
}

impl Default for RootMotionDelta {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

// ---------------------------------------------------------------------------
// RootMotionMode
// ---------------------------------------------------------------------------

/// How root motion is applied to the entity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RootMotionMode {
    /// Root motion is discarded.
    #[default]
    None,
    /// Root motion is applied directly to `LocalTransform3D`.
    Transform,
    /// Root motion is converted to rigidbody velocity via the physics system.
    Physics,
    /// Root motion is exposed to C# game scripts; the game code handles it.
    Script,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_root_motion_delta_default() {
        let delta = RootMotionDelta::default();
        assert_eq!(delta.translation, Vec3::ZERO);
        assert_eq!(delta.rotation, Quat::IDENTITY);
    }
}
