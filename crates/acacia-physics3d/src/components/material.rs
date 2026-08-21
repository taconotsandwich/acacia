use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CombineMode3D {
    #[default]
    Average,
    Minimum,
    Maximum,
    Multiply,
}

impl CombineMode3D {
    pub fn priority(self) -> u8 {
        match self {
            Self::Average => 1,
            Self::Minimum => 2,
            Self::Multiply => 3,
            Self::Maximum => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhysicsMaterial3D {
    pub friction: f32,
    pub restitution: f32,
    pub friction_combine: CombineMode3D,
    pub restitution_combine: CombineMode3D,
}

impl Default for PhysicsMaterial3D {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.0,
            friction_combine: CombineMode3D::Average,
            restitution_combine: CombineMode3D::Average,
        }
    }
}

impl PhysicsMaterial3D {
    /// Resolve the effective value between two materials for a given property.
    pub fn resolve(
        a_value: f32,
        a_mode: CombineMode3D,
        b_value: f32,
        b_mode: CombineMode3D,
    ) -> f32 {
        let mode = if a_mode.priority() >= b_mode.priority() {
            a_mode
        } else {
            b_mode
        };
        match mode {
            CombineMode3D::Average => (a_value + b_value) / 2.0,
            CombineMode3D::Minimum => a_value.min(b_value),
            CombineMode3D::Maximum => a_value.max(b_value),
            CombineMode3D::Multiply => a_value * b_value,
        }
    }

    /// Resolve effective friction between two materials.
    pub fn resolve_friction(a: &Self, b: &Self) -> f32 {
        Self::resolve(
            a.friction,
            a.friction_combine,
            b.friction,
            b.friction_combine,
        )
    }

    /// Resolve effective restitution between two materials.
    pub fn resolve_restitution(a: &Self, b: &Self) -> f32 {
        Self::resolve(
            a.restitution,
            a.restitution_combine,
            b.restitution,
            b.restitution_combine,
        )
    }
}

#[cfg(test)]
#[path = "../tests/components/material/mod.rs"]
mod tests;
