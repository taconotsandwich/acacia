use serde::{Deserialize, Serialize};

/// Simulation dynamic mode of a rigid body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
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
    pub const fn from_u8(value: u8) -> Option<Self> {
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
pub enum CombineMode {
    #[default]
    Average = 0,
    Minimum = 1,
    Maximum = 2,
    Multiply = 3,
}

impl CombineMode {
    pub const fn from_u8(value: u8) -> Option<Self> {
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
pub enum PhysicsEventPhase {
    Enter = 0,
    Stay = 1,
    Exit = 2,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_type_default_and_from_u8() {
        assert_eq!(BodyType::default(), BodyType::Dynamic);
        assert_eq!(BodyType::from_u8(0), Some(BodyType::Dynamic));
        assert_eq!(BodyType::from_u8(1), Some(BodyType::Kinematic));
        assert_eq!(BodyType::from_u8(2), Some(BodyType::Static));
        assert_eq!(BodyType::from_u8(3), None);
    }

    #[test]
    fn combine_mode_priority_resolve_and_from_u8() {
        assert!(CombineMode::Maximum.priority() > CombineMode::Multiply.priority());
        assert!(CombineMode::Multiply.priority() > CombineMode::Minimum.priority());
        assert!(CombineMode::Minimum.priority() > CombineMode::Average.priority());

        assert_eq!(CombineMode::from_u8(0), Some(CombineMode::Average));
        assert_eq!(CombineMode::from_u8(1), Some(CombineMode::Minimum));
        assert_eq!(CombineMode::from_u8(2), Some(CombineMode::Maximum));
        assert_eq!(CombineMode::from_u8(3), Some(CombineMode::Multiply));
        assert_eq!(CombineMode::from_u8(4), None);

        assert!(
            (CombineMode::resolve(0.2, CombineMode::Maximum, 0.8, CombineMode::Average) - 0.8).abs() < f32::EPSILON
        );
    }
}
