//! 2D lighting component types.
//!
//! Color is `glam::Vec3` (linear RGB, no alpha), matching the 3D light
//! convention in `acacia-render`. Intensity is a linear multiplier with no
//! unit implied — games that want physically-based units should scale by the
//! camera exposure in a post-pass.

use acacia_ecs::{Component, Resource};
use glam::{Vec2, Vec3};

fn default_enabled() -> bool {
    true
}

/// Emits light in all directions from a single 2D point.
#[derive(
    Debug,
    Clone,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    Component,
    acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.PointLight2D",
    category = Rendering,
    dimension = Requires2D
)]
pub struct PointLight2D {
    #[serde(default = "default_enabled")]
    #[node_component(rename = "Enabled", default = true)]
    pub enabled: bool,
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
    pub intensity: f32,
    /// Attenuation cutoff distance in world units.
    #[node_component(rename = "Radius", default = 5.0)]
    pub radius: f32,
    /// Falloff exponent: 1.0 = linear, 2.0 = quadratic.
    #[node_component(rename = "Falloff", default = 1.0)]
    pub falloff: f32,
}

impl Default for PointLight2D {
    fn default() -> Self {
        Self {
            enabled: true,
            color: Vec3::ONE,
            intensity: 1.0,
            radius: 5.0,
            falloff: 1.0,
        }
    }
}

/// Emits light along a fixed direction across the whole scene.
#[derive(
    Debug,
    Clone,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    Component,
    acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.DirectionalLight2D",
    category = Rendering,
    dimension = Requires2D
)]
pub struct DirectionalLight2D {
    #[serde(default = "default_enabled")]
    #[node_component(rename = "Enabled", default = true)]
    pub enabled: bool,
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
    pub intensity: f32,
    /// Normalized direction the light travels (not the direction it faces).
    #[node_component(
        rename = "Direction",
        group = crate::node_descriptors::lights::LightDirectionKeys
    )]
    pub direction: Vec2,
}

impl Default for DirectionalLight2D {
    fn default() -> Self {
        Self {
            enabled: true,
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
#[derive(
    Debug,
    Clone,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    Component,
    acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.AmbientLight2D",
    category = Rendering,
    dimension = Requires2D
)]
pub struct AmbientLight2D {
    #[serde(default = "default_enabled")]
    #[node_component(rename = "Enabled", default = true)]
    pub enabled: bool,
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
    pub intensity: f32,
}

impl Default for AmbientLight2D {
    fn default() -> Self {
        Self {
            enabled: true,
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
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    Component,
    acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.ShadowCaster2D",
    category = Rendering,
    dimension = Requires2D
)]
pub struct ShadowCaster2D {
    #[node_component(
        rename = "Shape",
        group = crate::node_descriptors::shadowcaster2d::ShadowShapeKey
    )]
    pub shape: Vec<Vec2>,
}

/// Marker resource inserted by `LightPlugin2D`.
///
/// The sprite render feature reads for this resource in its own `build()` to
/// decide whether to enable the normal-map MRT second attachment (Phase 3).
/// If the resource is absent the sprite pass writes a single color target as
/// normal and the `light2d` render pass is never added to the graph.
#[derive(Debug, Default)]
pub struct LightActive2D;

impl Resource for LightActive2D {}

/// Per-frame camera viewport data written by the sprite frame-prep system and
/// read by `prepare_lights_2d` for point-light CPU culling and by the light2d
/// render feature for GPU world-position reconstruction.
///
/// `acacia-render2d` depends on `acacia-light2d`, so this resource lives here
/// (upstream) and is written there (downstream). When `LightActive2D` is not
/// in the world the sprite prep system skips writing it. When no `Camera2D`
/// exists `prepare_lights_2d` falls back to "include all point lights" rather
/// than reading this resource.
#[derive(Debug, Clone, Copy, Default)]
pub struct LightViewport2D {
    /// World-space viewport bounds: [min.x, min.y, max.x, max.y].
    ///
    /// Used by `prepare_lights_2d` to cull point lights whose bounding circles
    /// don't intersect the expanded viewport.
    pub world_rect: [f32; 4],
    /// Camera world position and half-extents: [cam_x, cam_y, half_w, half_h].
    ///
    /// Uploaded to the GPU as a uniform so the light2d fragment shader can
    /// reconstruct each fragment's world position from its screen-space UV:
    /// ```wgsl
    /// let world_x = cam_uniform.x + (uv.x * 2.0 - 1.0) * cam_uniform.z;
    /// let world_y = cam_uniform.y + (1.0 - uv.y * 2.0) * cam_uniform.w;
    /// ```
    pub cam_uniform: [f32; 4],
}

impl Resource for LightViewport2D {}
