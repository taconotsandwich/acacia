use serde::{Deserialize, Serialize};

/// Four-bone skinning influence for one vertex, matching `Acacia.Engine.Rendering3D.SkinInfluence`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SkinInfluence {
    pub joint0: u16,
    pub joint1: u16,
    pub joint2: u16,
    pub joint3: u16,
    pub weight0: f32,
    pub weight1: f32,
    pub weight2: f32,
    pub weight3: f32,
}

impl SkinInfluence {
    /// Creates an influence from explicit joint indices and normalized weights.
    #[expect(
        clippy::too_many_arguments,
        reason = "Matches C# SkinInfluence 8-parameter constructor"
    )]
    pub const fn new(
        joint0: u16,
        joint1: u16,
        joint2: u16,
        joint3: u16,
        weight0: f32,
        weight1: f32,
        weight2: f32,
        weight3: f32,
    ) -> Self {
        Self {
            joint0,
            joint1,
            joint2,
            joint3,
            weight0,
            weight1,
            weight2,
            weight3,
        }
    }

    /// Creates an influence from packed `[joint0..joint3]` and `[weight0..weight3]` arrays.
    #[doc(hidden)]
    pub const fn from_arrays(joints: [u16; 4], weights: [f32; 4]) -> Self {
        Self {
            joint0: joints[0],
            joint1: joints[1],
            joint2: joints[2],
            joint3: joints[3],
            weight0: weights[0],
            weight1: weights[1],
            weight2: weights[2],
            weight3: weights[3],
        }
    }

    /// Joint palette indices `[joint0, joint1, joint2, joint3]`.
    #[doc(hidden)]
    pub const fn joints(self) -> [u16; 4] {
        [self.joint0, self.joint1, self.joint2, self.joint3]
    }

    /// Blend weights `[weight0, weight1, weight2, weight3]`.
    #[doc(hidden)]
    pub const fn weights(self) -> [f32; 4] {
        [self.weight0, self.weight1, self.weight2, self.weight3]
    }
}

#[cfg(test)]
#[path = "tests/skin/mod.rs"]
mod tests;
