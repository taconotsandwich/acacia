use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CombineMode {
    #[default]
    Average,
    Minimum,
    Maximum,
    Multiply,
}

impl CombineMode {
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
pub struct PhysicsMaterial {
    pub friction: f32,
    pub restitution: f32,
    pub friction_combine: CombineMode,
    pub restitution_combine: CombineMode,
}

impl Default for PhysicsMaterial {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.0,
            friction_combine: CombineMode::Average,
            restitution_combine: CombineMode::Average,
        }
    }
}

impl PhysicsMaterial {
    /// Resolve the effective value between two materials for a given property.
    pub fn resolve(a_value: f32, a_mode: CombineMode, b_value: f32, b_mode: CombineMode) -> f32 {
        let mode = if a_mode.priority() >= b_mode.priority() {
            a_mode
        } else {
            b_mode
        };
        match mode {
            CombineMode::Average => (a_value + b_value) / 2.0,
            CombineMode::Minimum => a_value.min(b_value),
            CombineMode::Maximum => a_value.max(b_value),
            CombineMode::Multiply => a_value * b_value,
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
mod tests {
    use super::*;

    #[test]
    fn material_defaults() {
        let mat = PhysicsMaterial::default();
        assert_eq!(mat.friction, 0.5);
        assert_eq!(mat.restitution, 0.0);
        assert_eq!(mat.friction_combine, CombineMode::Average);
        assert_eq!(mat.restitution_combine, CombineMode::Average);
    }

    #[test]
    fn combine_mode_priority_order() {
        assert!(CombineMode::Maximum.priority() > CombineMode::Multiply.priority());
        assert!(CombineMode::Multiply.priority() > CombineMode::Minimum.priority());
        assert!(CombineMode::Minimum.priority() > CombineMode::Average.priority());
    }

    #[test]
    fn resolve_average() {
        let result = PhysicsMaterial::resolve(0.4, CombineMode::Average, 0.6, CombineMode::Average);
        assert!((result - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn resolve_maximum_wins_over_average() {
        let a = PhysicsMaterial {
            friction: 0.2,
            friction_combine: CombineMode::Maximum,
            ..Default::default()
        };
        let b = PhysicsMaterial {
            friction: 0.8,
            friction_combine: CombineMode::Average,
            ..Default::default()
        };
        let result = PhysicsMaterial::resolve_friction(&a, &b);
        assert!((result - 0.8).abs() < f32::EPSILON);
    }

    #[test]
    fn resolve_multiply() {
        let result =
            PhysicsMaterial::resolve(0.5, CombineMode::Multiply, 0.4, CombineMode::Multiply);
        assert!((result - 0.2).abs() < f32::EPSILON);
    }

    #[test]
    fn resolve_minimum() {
        let result = PhysicsMaterial::resolve(0.3, CombineMode::Minimum, 0.7, CombineMode::Minimum);
        assert!((result - 0.3).abs() < f32::EPSILON);
    }

    #[test]
    fn material_serde_round_trip() {
        let mat = PhysicsMaterial {
            friction: 0.3,
            restitution: 0.8,
            friction_combine: CombineMode::Maximum,
            restitution_combine: CombineMode::Multiply,
        };
        let json = serde_json::to_string(&mat).unwrap();
        let deserialized: PhysicsMaterial = serde_json::from_str(&json).unwrap();
        assert_eq!(mat, deserialized);
    }
}
