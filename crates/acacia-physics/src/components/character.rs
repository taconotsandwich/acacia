use acacia_ecs::Component;
use bitflags::bitflags;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use acacia_core::Entity;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CharacterShape {
    Capsule { half_height: f32, radius: f32 },
    Box { half_extents: Vec3 },
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CollisionFlags: u32 {
        const NONE = 0;
        const SIDES = 1;
        const ABOVE = 2;
        const BELOW = 4;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
pub struct CharacterController3D {
    pub shape: CharacterShape,
    pub skin_width: f32,
    pub slope_limit: f32,
    pub step_height: f32,
    pub gravity_scale: f32,
    pub snap_to_ground: f32,
    pub layers: u32,
    pub max_iterations: u32,
    #[serde(skip)]
    pub is_grounded: bool,
    #[serde(skip)]
    pub ground_normal: Vec3,
    #[serde(skip)]
    pub velocity: Vec3,
    #[serde(skip)]
    pub ground_entity: Option<Entity>,
    #[serde(skip)]
    pub ground_velocity: Vec3,
}

impl Default for CharacterController3D {
    fn default() -> Self {
        Self {
            shape: CharacterShape::Capsule {
                half_height: 0.5,
                radius: 0.3,
            },
            skin_width: 0.02,
            slope_limit: std::f32::consts::FRAC_PI_4,
            step_height: 0.3,
            gravity_scale: 1.0,
            snap_to_ground: 0.1,
            layers: u32::MAX,
            max_iterations: 4,
            is_grounded: false,
            ground_normal: Vec3::ZERO,
            velocity: Vec3::ZERO,
            ground_entity: None,
            ground_velocity: Vec3::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values() {
        let cc = CharacterController3D::default();
        assert!(
            matches!(cc.shape, CharacterShape::Capsule { half_height, radius } if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6)
        );
        assert!((cc.skin_width - 0.02).abs() < 1e-6);
        assert!((cc.slope_limit - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
        assert!((cc.step_height - 0.3).abs() < 1e-6);
        assert!((cc.gravity_scale - 1.0).abs() < 1e-6);
        assert!((cc.snap_to_ground - 0.1).abs() < 1e-6);
        assert_eq!(cc.layers, u32::MAX);
        assert_eq!(cc.max_iterations, 4);
        assert!(!cc.is_grounded);
        assert_eq!(cc.ground_normal, Vec3::ZERO);
        assert_eq!(cc.velocity, Vec3::ZERO);
        assert!(cc.ground_entity.is_none());
        assert_eq!(cc.ground_velocity, Vec3::ZERO);
    }

    #[test]
    fn serde_round_trip_skips_runtime_state() {
        let cc = CharacterController3D {
            is_grounded: true,
            ground_normal: Vec3::Y,
            velocity: Vec3::new(1.0, 2.0, 3.0),
            ground_entity: Some(Entity::new(42, 1)),
            ground_velocity: Vec3::new(0.5, 0.0, 0.0),
            ..CharacterController3D::default()
        };

        let json = serde_json::to_string(&cc).unwrap();
        let deserialized: CharacterController3D = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.shape, cc.shape);
        assert_eq!(deserialized.skin_width, cc.skin_width);
        assert_eq!(deserialized.slope_limit, cc.slope_limit);
        assert_eq!(deserialized.step_height, cc.step_height);
        assert_eq!(deserialized.gravity_scale, cc.gravity_scale);
        assert_eq!(deserialized.snap_to_ground, cc.snap_to_ground);
        assert_eq!(deserialized.layers, cc.layers);
        assert_eq!(deserialized.max_iterations, cc.max_iterations);

        assert!(!deserialized.is_grounded);
        assert_eq!(deserialized.ground_normal, Vec3::ZERO);
        assert_eq!(deserialized.velocity, Vec3::ZERO);
        assert!(deserialized.ground_entity.is_none());
        assert_eq!(deserialized.ground_velocity, Vec3::ZERO);
    }

    #[test]
    fn collision_flags_operations() {
        let mut flags = CollisionFlags::NONE;
        assert!(!flags.contains(CollisionFlags::BELOW));

        flags |= CollisionFlags::BELOW;
        assert!(flags.contains(CollisionFlags::BELOW));
        assert!(!flags.contains(CollisionFlags::SIDES));

        flags |= CollisionFlags::SIDES;
        assert!(flags.contains(CollisionFlags::BELOW));
        assert!(flags.contains(CollisionFlags::SIDES));
        assert!(!flags.contains(CollisionFlags::ABOVE));

        let combined = CollisionFlags::SIDES | CollisionFlags::ABOVE;
        assert!(combined.contains(CollisionFlags::SIDES));
        assert!(combined.contains(CollisionFlags::ABOVE));
        assert!(!combined.contains(CollisionFlags::BELOW));
    }

    #[test]
    fn collision_flags_bits() {
        assert_eq!(CollisionFlags::NONE.bits(), 0);
        assert_eq!(CollisionFlags::SIDES.bits(), 1);
        assert_eq!(CollisionFlags::ABOVE.bits(), 2);
        assert_eq!(CollisionFlags::BELOW.bits(), 4);
    }

    #[test]
    fn character_shape_variants() {
        let capsule = CharacterShape::Capsule {
            half_height: 1.0,
            radius: 0.5,
        };
        assert!(matches!(capsule, CharacterShape::Capsule { .. }));

        let box_shape = CharacterShape::Box {
            half_extents: Vec3::ONE,
        };
        assert!(matches!(box_shape, CharacterShape::Box { .. }));
    }

    #[test]
    fn component_name() {
        assert_eq!(CharacterController3D::name(), "CharacterController3D");
    }
}
