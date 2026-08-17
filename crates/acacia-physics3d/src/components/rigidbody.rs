use acacia_ecs::Component;
use glam::BVec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BodyType3D {
    #[default]
    Dynamic,
    Kinematic,
    Static,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
pub struct Rigidbody3D {
    pub body_type: BodyType3D,
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub freeze_rotation: BVec3,
    pub freeze_position: BVec3,
    pub ccd_enabled: bool,
    pub mass_override: Option<f32>,
}

impl Default for Rigidbody3D {
    fn default() -> Self {
        Self {
            body_type: BodyType3D::Dynamic,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.05,
            freeze_rotation: BVec3::FALSE,
            freeze_position: BVec3::FALSE,
            ccd_enabled: false,
            mass_override: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rigidbody_defaults() {
        let rb = Rigidbody3D::default();
        assert_eq!(rb.body_type, BodyType3D::Dynamic);
        assert_eq!(rb.gravity_scale, 1.0);
        assert_eq!(rb.linear_damping, 0.0);
        assert_eq!(rb.angular_damping, 0.05);
        assert_eq!(rb.freeze_rotation, BVec3::FALSE);
        assert_eq!(rb.freeze_position, BVec3::FALSE);
        assert!(!rb.ccd_enabled);
        assert!(rb.mass_override.is_none());
    }

    #[test]
    fn body_type_default_is_dynamic() {
        assert_eq!(BodyType3D::default(), BodyType3D::Dynamic);
    }

    #[test]
    fn rigidbody_serde_round_trip() {
        let rb = Rigidbody3D {
            body_type: BodyType3D::Kinematic,
            gravity_scale: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.2,
            freeze_rotation: BVec3::new(true, false, true),
            freeze_position: BVec3::new(false, true, false),
            ccd_enabled: true,
            mass_override: Some(10.0),
        };
        let json = serde_json::to_string(&rb).unwrap();
        let deserialized: Rigidbody3D = serde_json::from_str(&json).unwrap();
        assert_eq!(rb, deserialized);
    }

    #[test]
    fn component_name() {
        assert_eq!(Rigidbody3D::name(), "Rigidbody3D");
    }
}
