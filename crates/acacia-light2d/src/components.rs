//! 2D lighting component types.
//!
//! Color is `glam::Vec3` (linear RGB, no alpha), matching the 3D light
//! convention in `acacia-render`. Intensity is a linear multiplier with no
//! unit implied — games that want physically-based units should scale by the
//! camera exposure in a post-pass.

use acacia_ecs::{Component, Resource};
use glam::{Vec2, Vec3};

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
    icon = acacia_node::EditorIcons::LIGHT_BULB,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct PointLight2D {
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
    icon = acacia_node::EditorIcons::SUN,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct DirectionalLight2D {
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
    icon = acacia_node::EditorIcons::SUN,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct AmbientLight2D {
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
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
    icon = acacia_node::EditorIcons::MOON,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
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
    /// Camera world position and half-extents, [cam_x, cam_y, half_w, half_h]:
    /// the world the camera's viewport shows.
    pub cam_uniform: [f32; 4],
    /// The part of its target the camera's viewport covers.
    pub viewport: acacia_render::CameraViewport,
}

impl LightViewport2D {
    /// The uniform the light2d fragment shader reconstructs each fragment's
    /// world position with, for a pass whose UVs span `rect`, a pixel rect on
    /// the camera's `target_width` x `target_height` target:
    /// ```wgsl
    /// let world_x = cam_uniform.x + (uv.x * 2.0 - 1.0) * cam_uniform.z;
    /// let world_y = cam_uniform.y + (1.0 - uv.y * 2.0) * cam_uniform.w;
    /// ```
    pub fn uniform_over(
        &self,
        target_width: u32,
        target_height: u32,
        rect: (u32, u32, u32, u32),
    ) -> [f32; 4] {
        let camera = self.viewport.pixel_rect(target_width, target_height);
        let [x, y, half_width, half_height] = self.cam_uniform;
        let (width, height) = (camera.width.max(1) as f32, camera.height.max(1) as f32);
        let (rect_x, rect_y, rect_width, rect_height) =
            (rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32);
        // How far the middle of `rect` sits from the middle of the camera's
        // viewport, in pixels, down the target.
        let offset_x = rect_x + rect_width * 0.5 - (camera.x as f32 + width * 0.5);
        let offset_y = rect_y + rect_height * 0.5 - (camera.y as f32 + height * 0.5);
        [
            x + 2.0 * half_width * offset_x / width,
            y - 2.0 * half_height * offset_y / height,
            half_width * rect_width / width,
            half_height * rect_height / height,
        ]
    }
}

impl Resource for LightViewport2D {}
