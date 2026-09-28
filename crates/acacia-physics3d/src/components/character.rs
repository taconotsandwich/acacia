use acacia_ecs::Component;
use bitflags::bitflags;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use acacia_core::Entity;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CharacterShape3D {
    Capsule { half_height: f32, radius: f32 },
    Box { half_extents: Vec3 },
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CollisionFlags3D: u32 {
        const NONE = 0;
        const SIDES = 1;
        const ABOVE = 2;
        const BELOW = 4;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
pub struct CharacterController3D {
    pub shape: CharacterShape3D,
    pub skin_width: f32,
    pub slope_limit: f32,
    pub step_height: f32,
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
}

impl Default for CharacterController3D {
    fn default() -> Self {
        Self {
            shape: CharacterShape3D::Capsule {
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
            ground_normal: Vec3::ZERO,
            velocity: Vec3::ZERO,
            ground_entity: None,
        }
    }
}

#[cfg(test)]
#[path = "../tests/components/character/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for CharacterController3D {}
