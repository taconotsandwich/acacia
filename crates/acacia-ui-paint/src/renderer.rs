//! The renderer facts the UI layer is allowed to ask for.
//!
//! `acacia-ui` decides where a canvas sits and what the pointer hit; both
//! answers depend on the renderer -- which cameras exist, what rectangle each
//! one owns, and what view the frame is being drawn through. Those questions
//! are asked here, and the answers come back as this crate's own records, so
//! the layer that mounts documents never names a render type.
//!
//! Nothing here is a translation layer for its own sake: every function is a
//! question `acacia-ui` used to ask `acacia-render` directly, and every record
//! is the part of the answer the UI actually reads.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{
    CameraViewport, CameraViewportProviders, CurrentRenderView, RenderPipeline, RenderViewSpace,
    FRAME_TARGET_GRAPH_OUTPUT,
};
use glam::{Mat4, Quat};

use crate::authored_features::register_authored_feature_constructors;
use crate::feature::UiOverlayTargetFeature;

/// The fraction of its render target a camera draws into.
///
/// Already sanitized: the values are finite, inside `0..=1`, and the rectangle
/// has area, because [`collect_ui_camera_viewports`] sanitizes on the way in.
/// A canvas can therefore multiply by them without checking anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiCameraViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl UiCameraViewport {
    /// The whole target.
    pub const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    /// `[x, y, width, height]`, the shape layout, paint and hit testing pass
    /// around.
    pub fn as_array(self) -> [f32; 4] {
        [self.x, self.y, self.width, self.height]
    }
}

impl From<CameraViewport> for UiCameraViewport {
    fn from(viewport: CameraViewport) -> Self {
        let viewport = viewport.sanitized();
        Self {
            x: viewport.x,
            y: viewport.y,
            width: viewport.width,
            height: viewport.height,
        }
    }
}

/// The space the frame's view draws in. UI canvases placed in the world are
/// oriented differently in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiViewSpace {
    World2D,
    World3D,
}

/// The view a world-space canvas is being looked at through.
///
/// Hit testing needs exactly three things from the frame's camera: which space
/// it draws in, the matrix that carries a world point to clip space, and the
/// rotation a canvas copies when it faces the camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiViewProjection {
    pub space: UiViewSpace,
    pub view_projection: Mat4,
    pub camera_rotation: Quat,
}

/// Answers whether an entity is a camera a canvas may target.
///
/// The same shape the renderer packages register: a 2D renderer says yes to its
/// own camera component, a 3D renderer to its own.
pub type UiCameraTargetValidator = fn(world: &World, target: Entity) -> bool;

/// Make sure the world can answer camera questions at all.
///
/// The registry is shared with the renderer packages, which register into it
/// from their own plugins; whichever plugin builds first creates it.
pub fn ensure_ui_camera_viewports(world: &mut World) {
    if world.get_resource::<CameraViewportProviders>().is_none() {
        world.insert_resource(CameraViewportProviders::new());
    }
}

/// Teach the world that `validator` recognises camera targets.
///
/// Renderer packages register through `acacia-render` directly; this is the
/// door for a caller that owns UI but not a renderer.
pub fn register_ui_camera_target_validator(world: &mut World, validator: UiCameraTargetValidator) {
    ensure_ui_camera_viewports(world);
    world
        .resource_mut::<CameraViewportProviders>()
        .register_target_validator(validator);
}

/// Replace `viewports` with the rectangle every live camera owns.
pub fn collect_ui_camera_viewports(
    world: &World,
    viewports: &mut HashMap<Entity, UiCameraViewport>,
) {
    let mut collected: HashMap<Entity, CameraViewport> = HashMap::new();
    acacia_render::collect_camera_viewports(world, &mut collected);
    viewports.clear();
    viewports.extend(
        collected
            .into_iter()
            .map(|(entity, viewport)| (entity, UiCameraViewport::from(viewport))),
    );
}

/// Whether `target` is an entity a canvas may name as its screen camera.
pub fn is_ui_camera_target(world: &World, target: Entity) -> bool {
    acacia_render::is_camera_target(world, target)
}

/// The view the frame is being drawn through, if one is current.
pub fn current_ui_view_projection(world: &World) -> Option<UiViewProjection> {
    let view = world.get_resource::<CurrentRenderView>()?;
    Some(UiViewProjection {
        space: match view.space {
            RenderViewSpace::World2D => UiViewSpace::World2D,
            RenderViewSpace::World3D => UiViewSpace::World3D,
        },
        view_projection: view.view_projection,
        camera_rotation: view.camera_rotation,
    })
}

/// Physical raster pixels per world-text layout pixel in the active camera.
/// The same world-plane matrix and camera rectangle are used when drawing.
pub fn world_ui_raster_scale(world: &World, entry: &crate::UiCanvasDrawEntry) -> Option<f32> {
    let view = world.get_resource::<CurrentRenderView>()?;
    let matrix = crate::feature::render::world_canvas_matrix(entry, world, &view)?;
    let screen = world.get_resource::<acacia_render::ScreenSize>()?;
    let mut viewports = HashMap::new();
    acacia_render::collect_camera_viewports(world, &mut viewports);
    let viewport = view
        .entity
        .and_then(|entity| viewports.get(&entity).copied())
        .unwrap_or_default()
        .pixel_rect(screen.width.max(1), screen.height.max(1));
    let to_pixel = |point: glam::Vec3| {
        let projected = matrix.project_point3(point);
        glam::Vec2::new(
            projected.x * viewport.width as f32 * 0.5,
            projected.y * viewport.height as f32 * 0.5,
        )
    };
    let origin = to_pixel(glam::Vec3::ZERO);
    let scale = (to_pixel(glam::Vec3::X) - origin)
        .length()
        .max((to_pixel(glam::Vec3::Y) - origin).length());
    (scale.is_finite() && scale > 0.0).then_some(scale.max(0.0001))
}

/// Register this crate's authored overlay feature constructors into `world`.
///
/// The registry-taking [`register_authored_feature_constructors`] stays the
/// shared convention for callers that already hold one; this is the door for a
/// plugin that holds only a world.
pub fn install_authored_feature_constructors(world: &mut World) {
    register_authored_feature_constructors(RenderFeatureConstructorRegistry::ensure_in(world));
}

/// Put world UI and the screen overlay into the world's pipeline, if it has one.
///
/// A world assembled without a renderer simply has no pipeline, and the UI
/// still mounts, lays out and paints into its draw lists.
pub fn insert_ui_features(world: &mut World, overlay_target: &'static str) {
    if let Some(pipeline) = world.get_resource_mut::<RenderPipeline>() {
        if !pipeline.has_feature("acacia::ui_world_space") {
            let depth = pipeline.has_feature("acacia::opaque_unlit")
                || pipeline.has_feature("acacia::gbuffer");
            let target = if pipeline.has_feature("acacia::composite") {
                "ldr"
            } else {
                overlay_target
            };
            let index = pipeline
                .feature_index("acacia::anti_aliasing")
                .or_else(|| pipeline.feature_index("acacia::composite"))
                .unwrap_or(pipeline.feature_count());
            pipeline.insert_feature(
                index,
                Box::new(crate::UiWorldSpaceFeature::new(target, depth)),
            );
        }
        insert_overlay_feature_into(pipeline, overlay_target);
    }
}

/// Where the overlay belongs relative to the pass that composites the frame.
///
/// Drawing to the graph output means drawing after the composite; drawing to a
/// target the composite consumes means drawing before it. With neither pass
/// present the overlay follows the tone map, and failing that it goes last.
pub(crate) fn insert_overlay_feature_into(
    pipeline: &mut RenderPipeline,
    overlay_target: &'static str,
) {
    if pipeline.has_feature("acacia::ui_overlay") {
        return;
    }

    let idx = pipeline
        .feature_index("acacia::composite")
        .map(|index| {
            if overlay_target == FRAME_TARGET_GRAPH_OUTPUT {
                index + 1
            } else {
                index
            }
        })
        .or_else(|| {
            pipeline
                .feature_index("acacia::tonemap")
                .map(|index| index + 1)
        })
        .unwrap_or(pipeline.feature_count());
    pipeline.insert_feature(idx, Box::new(UiOverlayTargetFeature::new(overlay_target)));
}

#[cfg(test)]
#[path = "tests/renderer/mod.rs"]
mod tests;
