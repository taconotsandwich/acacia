use glam::{Affine2, Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// 2D TRS pose (`position`, scalar angle `rotation` in radians, `scale`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodePose2D {
    pub position: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

impl NodePose2D {
    /// Identity 2D pose at origin with zero rotation and unit scale.
    pub const IDENTITY: Self = Self {
        position: Vec2::ZERO,
        rotation: 0.0,
        scale: Vec2::ONE,
    };

    /// Creates a 2D pose from position, rotation (radians), and scale.
    pub const fn new(position: Vec2, rotation: f32, scale: Vec2) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    /// Converts this pose to a 2D affine matrix (`scale`, `rotation`, `position`).
    pub fn to_affine(self) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }
}

impl Default for NodePose2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// 3D TRS pose (`position`, quaternion `rotation`, `scale`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodePose3D {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl NodePose3D {
    /// Identity 3D pose at origin with identity rotation and unit scale.
    pub const IDENTITY: Self = Self {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// Creates a 3D pose from position, quaternion rotation, and scale.
    pub const fn new(position: Vec3, rotation: Quat, scale: Vec3) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    /// Converts this pose to a 4x4 TRS transform matrix.
    pub fn to_mat4(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }

    /// Decomposes a TRS matrix into a [`NodePose3D`].
    pub fn from_mat4(matrix: Mat4) -> Self {
        let (scale, rotation, position) = matrix.to_scale_rotation_translation();
        Self {
            position,
            rotation,
            scale,
        }
    }
}

impl Default for NodePose3D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[cfg(test)]
#[path = "tests/node_pose/mod.rs"]
mod tests;
