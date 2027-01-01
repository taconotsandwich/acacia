use serde::{Deserialize, Serialize};

/// Simulation dynamic mode of a rigid body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum BodyType {
    #[default]
    #[serde(alias = "Dynamic")]
    Dynamic = 0,
    #[serde(alias = "Kinematic")]
    Kinematic = 1,
    #[serde(alias = "Static")]
    Static = 2,
}

impl BodyType {
    /// Decode a wire/FFI discriminant into a [`BodyType`].
    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Dynamic),
            1 => Some(Self::Kinematic),
            2 => Some(Self::Static),
            _ => None,
        }
    }
}

/// How two contacting physics materials combine friction or restitution.
///
/// Priority: `Maximum > Multiply > Minimum > Average` — the higher-priority
/// rule wins when two materials disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum CombineMode {
    #[default]
    Average = 0,
    Minimum = 1,
    Maximum = 2,
    Multiply = 3,
}

impl CombineMode {
    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Average),
            1 => Some(Self::Minimum),
            2 => Some(Self::Maximum),
            3 => Some(Self::Multiply),
            _ => None,
        }
    }

    pub const fn priority(self) -> u8 {
        match self {
            Self::Average => 1,
            Self::Minimum => 2,
            Self::Multiply => 3,
            Self::Maximum => 4,
        }
    }

    /// Resolve the effective material scalar for a contacting pair.
    pub fn resolve(a_value: f32, a_mode: Self, b_value: f32, b_mode: Self) -> f32 {
        let mode = if a_mode.priority() >= b_mode.priority() {
            a_mode
        } else {
            b_mode
        };
        match mode {
            Self::Average => (a_value + b_value) / 2.0,
            Self::Minimum => a_value.min(b_value),
            Self::Maximum => a_value.max(b_value),
            Self::Multiply => a_value * b_value,
        }
    }
}

/// Phase of a 2D or 3D physics collision or trigger event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum PhysicsEventPhase {
    /// The collision or trigger overlap began in this physics step.
    Enter = 0,
    /// The collision or trigger overlap continues from an earlier physics
    /// step. Sent on every step that leaves at least one body of the pair
    /// awake: a pair whose bodies are all asleep or static sends no `Stay`,
    /// and sends it again, with no second `Enter`, once one of them wakes.
    Stay = 1,
    /// The collision or trigger overlap ended in this physics step. Sent
    /// also when the pair ends while its bodies are asleep, as when a body
    /// is removed or a collider is disabled.
    Exit = 2,
}

#[cfg(test)]
#[path = "tests/physics.rs"]
mod tests;
