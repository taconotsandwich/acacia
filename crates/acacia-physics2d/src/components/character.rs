//! `CharacterController2D` — kinematic body controller mirroring the 3D
//! `CharacterController` in `crates/acacia-physics3d/src/components/character.rs`,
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
///   `snap_to_ground`, `layers`, `max_iterations`.
/// * Runtime state — `is_grounded`, `ground_normal`, `velocity`,
///   `ground_entity`. All `#[serde(skip)]` so they are
///   recomputed each tick rather than persisted to the node file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
pub struct CharacterController2D {
    pub shape: CharacterShape2D,
    pub skin_width: f32,
    pub slope_limit: f32,
    pub step_height: f32,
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
            snap_to_ground: 0.1,
            layers: u32::MAX,
            max_iterations: 4,
            is_grounded: false,
            ground_normal: Vec2::ZERO,
            velocity: Vec2::ZERO,
            ground_entity: None,
        }
    }
}

#[cfg(test)]
#[path = "../tests/components/character/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for CharacterController2D {}
