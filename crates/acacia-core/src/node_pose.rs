use serde::{Deserialize, Serialize};

use crate::{Matrix3x2, Matrix4x4, Quaternion, Vector2, Vector3};

/// 2D TRS pose (`position`, scalar angle `rotation` in radians, `scale`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodePose2D {
    pub position: Vector2,
    pub rotation: f32,
    pub scale: Vector2,
}

impl NodePose2D {
    /// Identity 2D pose at origin with zero rotation and unit scale.
    pub const IDENTITY: Self = Self {
        position: Vector2::ZERO,
        rotation: 0.0,
        scale: Vector2::ONE,
    };

    /// Creates a 2D pose from position, rotation (radians), and scale.
    pub const fn new(position: Vector2, rotation: f32, scale: Vector2) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    /// The matrix of this pose: it scales first, then rotates, then moves.
    pub fn to_matrix(self) -> Matrix3x2 {
        Matrix3x2::create_scale(self.scale)
            * Matrix3x2::create_rotation(self.rotation)
            * Matrix3x2::create_translation(self.position)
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
    pub position: Vector3,
    pub rotation: Quaternion,
    pub scale: Vector3,
}

impl NodePose3D {
    /// Identity 3D pose at origin with identity rotation and unit scale.
    pub const IDENTITY: Self = Self {
        position: Vector3::ZERO,
        rotation: Quaternion::IDENTITY,
        scale: Vector3::ONE,
    };

    /// Creates a 3D pose from position, quaternion rotation, and scale.
    pub const fn new(position: Vector3, rotation: Quaternion, scale: Vector3) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    /// The matrix of this pose: it scales first, then rotates, then moves.
    pub fn to_matrix(self) -> Matrix4x4 {
        Matrix4x4::create_scale(self.scale)
            * Matrix4x4::create_from_quaternion(self.rotation)
            * Matrix4x4::create_translation(self.position)
    }

    /// The pose of `matrix`, or `None` when it flattens space.
    pub fn from_matrix(matrix: Matrix4x4) -> Option<Self> {
        let (scale, rotation, position) = matrix.decompose()?;
        Some(Self {
            position,
            rotation,
            scale,
        })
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
