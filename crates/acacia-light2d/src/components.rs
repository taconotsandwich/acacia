//! 2D lighting component types.
//!
//! Color is `glam::Vec3` (linear RGB, no alpha), matching the 3D light
//! convention in `acacia-render`. Intensity is a linear multiplier with no
//! unit implied — games that want physically-based units should scale by the
//! camera exposure in a post-pass.

use acacia_ecs::{Component, Resource};
use glam::{Vec2, Vec3};

/// Emits light in all directions from a single 2D point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct PointLight2D {
    pub color: Vec3,
    pub intensity: f32,
    /// Attenuation cutoff distance in world units.
    pub radius: f32,
    /// Falloff exponent: 1.0 = linear, 2.0 = quadratic.
    pub falloff: f32,
}

impl Default for PointLight2D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 1.0,
            radius: 5.0,
            falloff: 1.0,
        }
    }
}

/// Emits light along a fixed direction across the whole scene.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct DirectionalLight2D {
    pub color: Vec3,
    pub intensity: f32,
    /// Normalized direction the light travels (not the direction it faces).
    pub direction: Vec2,
}

impl Default for DirectionalLight2D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 1.0,
            direction: Vec2::NEG_Y,
        }
    }
}

/// Constant background light that applies uniformly to all lit sprites.
///
/// This is a per-entity component (not a global `Resource`) so that scenes
/// can have ambient light authored via the node editor alongside other entities.
/// The renderer picks up all live `AmbientLight2D` components each frame and
/// accumulates them.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct AmbientLight2D {
    pub color: Vec3,
    pub intensity: f32,
}

impl Default for AmbientLight2D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 1.0,
        }
    }
}

/// Closed polygon (in local space) that occludes point light rays.
///
/// Vertices wind consistently and form a closed polygon in local entity
/// space; the renderer transforms them to world space via `GlobalTransform2D`
/// each frame. Concave polygons are supported — the shadow ray-cast operates
/// on all edges. An empty `shape` disables shadow casting without removing
/// the component.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct ShadowCaster2D {
    pub shape: Vec<Vec2>,
}

impl Default for ShadowCaster2D {
    fn default() -> Self {
        Self { shape: Vec::new() }
    }
}

/// Marker resource inserted by `Light2DPlugin`.
///
/// The sprite render feature reads for this resource in its own `build()` to
/// decide whether to enable the normal-map MRT second attachment (Phase 3).
/// If the resource is absent the sprite pass writes a single color target as
/// normal and the `light2d` render pass is never added to the graph.
#[derive(Debug, Default)]
pub struct Light2DActive;

impl Resource for Light2DActive {}
