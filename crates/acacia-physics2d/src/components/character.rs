//! `CharacterController2D` — kinematic body controller mirroring the 3D
//! `CharacterController` in `crates/acacia-physics/src/components/character.rs`,
//! modulo `Vec3 → Vec2`. The 2D capsule variant inherits the
//! rapier2d-native Y-axis convention used elsewhere in this crate (see
//! `Collider2D::Capsule` doc-comment).

use acacia_ecs::Component;
use bitflags::bitflags;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use acacia_core::Entity;

/// Shape the controller occupies. The 2D analogue of 3D `CharacterShape`,
/// with `Capsule` interpreted along the local Y axis (rapier2d convention),
/// matching `Collider2D::Capsule`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CharacterShape2D {
    Capsule { half_height: f32, radius: f32 },
    Box { half_extents: Vec2 },
}

bitflags! {
    /// Where the character contacted the world this frame. 2D mirror of the
    /// 3D `CollisionFlags` bitset.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CollisionFlags2D: u32 {
        const NONE = 0;
        const SIDES = 1;
        const ABOVE = 2;
        const BELOW = 4;
    }
}

/// Kinematic-body character controller. Mirrors the 3D `CharacterController`
/// shape field-for-field (modulo `Vec3 → Vec2`):
///
/// * Authoring fields — `shape`, `skin_width`, `slope_limit`, `step_height`,
///   `gravity_scale`, `snap_to_ground`, `layers`, `max_iterations`.
/// * Runtime state — `is_grounded`, `ground_normal`, `velocity`,
///   `ground_entity`, `ground_velocity`. All `#[serde(skip)]` so they are
///   recomputed each tick rather than persisted to the node file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
pub struct CharacterController2D {
    pub shape: CharacterShape2D,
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
    pub ground_normal: Vec2,
    #[serde(skip)]
    pub velocity: Vec2,
    #[serde(skip)]
    pub ground_entity: Option<Entity>,
    #[serde(skip)]
    pub ground_velocity: Vec2,
}

impl Default for CharacterController2D {
    fn default() -> Self {
        Self {
            shape: CharacterShape2D::Capsule {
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
            ground_normal: Vec2::ZERO,
            velocity: Vec2::ZERO,
            ground_entity: None,
            ground_velocity: Vec2::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values() {
        let cc = CharacterController2D::default();
        assert!(
            matches!(cc.shape, CharacterShape2D::Capsule { half_height, radius } if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6)
        );
        assert!((cc.skin_width - 0.02).abs() < 1e-6);
        assert!((cc.slope_limit - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
        assert!((cc.step_height - 0.3).abs() < 1e-6);
        assert!((cc.gravity_scale - 1.0).abs() < 1e-6);
        assert!((cc.snap_to_ground - 0.1).abs() < 1e-6);
        assert_eq!(cc.layers, u32::MAX);
        assert_eq!(cc.max_iterations, 4);
        assert!(!cc.is_grounded);
        assert_eq!(cc.ground_normal, Vec2::ZERO);
        assert_eq!(cc.velocity, Vec2::ZERO);
        assert!(cc.ground_entity.is_none());
        assert_eq!(cc.ground_velocity, Vec2::ZERO);
    }

    #[test]
    fn serde_round_trip_skips_runtime_state() {
        let cc = CharacterController2D {
            is_grounded: true,
            ground_normal: Vec2::Y,
            velocity: Vec2::new(1.0, 2.0),
            ground_entity: Some(Entity::new(42, 1)),
            ground_velocity: Vec2::new(0.5, 0.0),
            ..CharacterController2D::default()
        };

        let json = serde_json::to_string(&cc).unwrap();
        let deserialized: CharacterController2D = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.shape, cc.shape);
        assert_eq!(deserialized.skin_width, cc.skin_width);
        assert_eq!(deserialized.slope_limit, cc.slope_limit);
        assert_eq!(deserialized.step_height, cc.step_height);
        assert_eq!(deserialized.gravity_scale, cc.gravity_scale);
        assert_eq!(deserialized.snap_to_ground, cc.snap_to_ground);
        assert_eq!(deserialized.layers, cc.layers);
        assert_eq!(deserialized.max_iterations, cc.max_iterations);

        assert!(!deserialized.is_grounded);
        assert_eq!(deserialized.ground_normal, Vec2::ZERO);
        assert_eq!(deserialized.velocity, Vec2::ZERO);
        assert!(deserialized.ground_entity.is_none());
        assert_eq!(deserialized.ground_velocity, Vec2::ZERO);
    }

    #[test]
    fn collision_flags_operations() {
        let mut flags = CollisionFlags2D::NONE;
        assert!(!flags.contains(CollisionFlags2D::BELOW));

        flags |= CollisionFlags2D::BELOW;
        assert!(flags.contains(CollisionFlags2D::BELOW));
        assert!(!flags.contains(CollisionFlags2D::SIDES));

        flags |= CollisionFlags2D::SIDES;
        assert!(flags.contains(CollisionFlags2D::BELOW));
        assert!(flags.contains(CollisionFlags2D::SIDES));
        assert!(!flags.contains(CollisionFlags2D::ABOVE));

        let combined = CollisionFlags2D::SIDES | CollisionFlags2D::ABOVE;
        assert!(combined.contains(CollisionFlags2D::SIDES));
        assert!(combined.contains(CollisionFlags2D::ABOVE));
        assert!(!combined.contains(CollisionFlags2D::BELOW));
    }

    #[test]
    fn collision_flags_bits() {
        assert_eq!(CollisionFlags2D::NONE.bits(), 0);
        assert_eq!(CollisionFlags2D::SIDES.bits(), 1);
        assert_eq!(CollisionFlags2D::ABOVE.bits(), 2);
        assert_eq!(CollisionFlags2D::BELOW.bits(), 4);
    }

    #[test]
    fn character_shape_variants() {
        let capsule = CharacterShape2D::Capsule {
            half_height: 1.0,
            radius: 0.5,
        };
        assert!(matches!(capsule, CharacterShape2D::Capsule { .. }));

        let box_shape = CharacterShape2D::Box {
            half_extents: Vec2::ONE,
        };
        assert!(matches!(box_shape, CharacterShape2D::Box { .. }));
    }

    #[test]
    fn component_name() {
        assert_eq!(CharacterController2D::name(), "CharacterController2D");
    }
}
