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
use acacia_gpu::RenderTextureRegistry;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_render::{
    CameraRenderers, CameraSourceKind, CameraViewport, CameraViewportProviders, CurrentRenderView,
    FRAME_TARGET_GRAPH_OUTPUT, AcaciaRenderPipeline, RenderViewSpace,
};
use acacia_rhi::Handle;
use glam::{Mat4, Quat, Vec3};

use crate::authored_features::register_authored_feature_constructors;
use crate::feature::{AcaciaUIOverlayTargetFeature, AcaciaUIScreenCameraTargetFeature, AcaciaUIWorldSpaceFeature};

/// The fraction of its render target a camera draws into.
///
/// Already sanitized: the values are finite, inside `0..=1`, and the rectangle
/// has area, because [`collect_ui_camera_viewports`] sanitizes on the way in.
/// A canvas can therefore multiply by them without checking anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UICameraViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The size in pixels of the render texture the camera draws into, or
    /// `None` when it draws into its window. A texture no longer registered
    /// has no size, `[0, 0]`.
    pub texture_size: Option<[u32; 2]>,
}

impl UICameraViewport {
    /// The whole window.
    pub const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
        texture_size: None,
    };

    /// `[x, y, width, height]`, the shape layout, paint and hit testing pass
    /// around.
    pub fn as_array(self) -> [f32; 4] {
        [self.x, self.y, self.width, self.height]
    }
}

impl From<CameraViewport> for UICameraViewport {
    fn from(viewport: CameraViewport) -> Self {
        let viewport = viewport.sanitized();
        Self {
            x: viewport.x,
            y: viewport.y,
            width: viewport.width,
            height: viewport.height,
            texture_size: None,
        }
    }
}

/// The space the frame's view draws in. UI canvases placed in the world are
/// oriented differently in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UIViewSpace {
    World2D,
    World3D,
}

/// The view a world-space canvas is being looked at through.
///
/// Hit testing needs exactly three things from the frame's camera: which space
/// it draws in, the matrix that carries a world point to clip space, and the
/// rotation a canvas copies when it faces the camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UIViewProjection {
    pub space: UIViewSpace,
    pub view_projection: Mat4,
    pub camera_rotation: Quat,
}

/// Answers whether an entity is a camera a canvas may target.
///
/// The same shape the renderer packages register: a 2D renderer says yes to its
/// own camera component, a 3D renderer to its own.
pub type UICameraTargetValidator = fn(world: &World, target: Entity) -> bool;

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
pub fn register_ui_camera_target_validator(world: &mut World, validator: UICameraTargetValidator) {
    ensure_ui_camera_viewports(world);
    world
        .resource_mut::<CameraViewportProviders>()
        .register_target_validator(validator);
}

/// Replace `viewports` with the rectangle every live camera owns, and the
/// render texture it draws into when it draws into one.
pub fn collect_ui_camera_viewports(world: &World, viewports: &mut HashMap<Entity, UICameraViewport>) {
    let mut collected: HashMap<Entity, CameraViewport> = HashMap::new();
    acacia_render::collect_camera_viewports(world, &mut collected);
    let mut targets: HashMap<Entity, u64> = HashMap::new();
    acacia_render::collect_camera_target_textures(world, &mut targets);
    let registry = world.get_resource::<RenderTextureRegistry>();
    let texture_size = |entity: &Entity| {
        let bits = *targets.get(entity)?;
        Some(
            registry
                .as_deref()
                .and_then(|registry| registry.get(Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER)))
                .map_or([0, 0], |texture| [texture.width, texture.height]),
        )
    };
    viewports.clear();
    viewports.extend(collected.into_iter().map(|(entity, viewport)| {
        let texture_size = texture_size(&entity);
        (
            entity,
            UICameraViewport {
                texture_size,
                ..UICameraViewport::from(viewport)
            },
        )
    }));
}

/// Whether `target` is an entity a canvas may name as its screen camera.
pub fn is_ui_camera_target(world: &World, target: Entity) -> bool {
    acacia_render::is_camera_target(world, target)
}

/// The view the frame is being drawn through, if one is current.
pub fn current_ui_view_projection(world: &World) -> Option<UIViewProjection> {
    let view = world.get_resource::<CurrentRenderView>()?;
    Some(ui_view_projection(&view))
}

pub(crate) fn ui_view_projection(view: &CurrentRenderView) -> UIViewProjection {
    UIViewProjection {
        space: match view.space {
            RenderViewSpace::World2D => UIViewSpace::World2D,
            RenderViewSpace::World3D => UIViewSpace::World3D,
        },
        view_projection: view.view_projection,
        camera_rotation: view.camera_rotation,
    }
}

/// Where a world-space canvas on `placement` sits in the world `view` draws:
/// on its 3D transform in a 3D view, and on its 2D transform at z = 0 in a 2D
/// view or on a 2D node a 3D view sees. A canvas facing the camera takes the
/// view's rotation instead of its own.
pub fn ui_canvas_world_transform(
    world: &World,
    placement: Entity,
    face_camera: bool,
    view: &UIViewProjection,
) -> Option<Mat4> {
    let placed_3d = (view.space == UIViewSpace::World3D)
        .then(|| placement_3d(world, placement))
        .flatten();
    let (scale, rotation, position) = placed_3d.or_else(|| placement_2d(world, placement))?;
    let rotation = match (face_camera, view.space) {
        (false, _) => rotation,
        (true, UIViewSpace::World3D) => view.camera_rotation,
        (true, UIViewSpace::World2D) => Quat::IDENTITY,
    };
    Some(Mat4::from_scale_rotation_translation(scale, rotation, position))
}

#[cfg(feature = "dimension-3d")]
fn placement_3d(world: &World, placement: Entity) -> Option<(Vec3, Quat, Vec3)> {
    let transform = world.get_component::<acacia_ecs::WorldTransform3D>(placement)?;
    Some((transform.scale, transform.rotation, transform.position))
}

#[cfg(not(feature = "dimension-3d"))]
fn placement_3d(_world: &World, _placement: Entity) -> Option<(Vec3, Quat, Vec3)> {
    None
}

#[cfg(feature = "dimension-2d")]
fn placement_2d(world: &World, placement: Entity) -> Option<(Vec3, Quat, Vec3)> {
    let transform = world.get_component::<acacia_ecs::WorldTransform2D>(placement)?;
    Some((
        Vec3::new(transform.scale.x, transform.scale.y, 1.0),
        Quat::from_rotation_z(transform.rotation),
        Vec3::new(transform.position.x, transform.position.y, 0.0),
    ))
}

#[cfg(not(feature = "dimension-2d"))]
fn placement_2d(_world: &World, _placement: Entity) -> Option<(Vec3, Quat, Vec3)> {
    None
}

/// Physical raster pixels per world-text layout pixel in the active camera.
/// The same world-plane matrix and camera rectangle are used when drawing.
pub fn world_ui_raster_scale(world: &World, entry: &crate::UICanvasDrawEntry) -> Option<f32> {
    let matrix = world_ui_pixel_matrix(world, entry)?;
    let origin = matrix.project_point3(glam::Vec3::ZERO);
    let scale = (matrix.project_point3(glam::Vec3::X) - origin)
        .truncate()
        .length()
        .max((matrix.project_point3(glam::Vec3::Y) - origin).truncate().length());
    (scale.is_finite() && scale > 0.0).then_some(scale.max(0.0001))
}

pub(crate) fn world_ui_pixel_grid(world: &World, entry: &crate::UICanvasDrawEntry) -> Option<crate::UIPixelGrid> {
    let matrix = world_ui_pixel_matrix(world, entry)?;
    // A perspective plane, rotation or skew has no shared physical row.
    if matrix.x_axis.w != 0.0 || matrix.y_axis.w != 0.0 || matrix.w_axis.w == 0.0 {
        return None;
    }
    let w = matrix.w_axis.w;
    let map = [
        matrix.x_axis.x / w,
        matrix.x_axis.y / w,
        matrix.y_axis.x / w,
        matrix.y_axis.y / w,
        matrix.w_axis.x / w,
        matrix.w_axis.y / w,
    ];
    crate::pixel_grid::uniform_pixel_grid(map)
}

fn world_ui_pixel_matrix(world: &World, entry: &crate::UICanvasDrawEntry) -> Option<Mat4> {
    let view = world.get_resource::<CurrentRenderView>()?;
    let matrix = crate::feature::render::world_canvas_matrix(entry, world, &view)?;
    let (width, height) = match view.target_texture {
        Some(bits) => {
            let targets = world.get_resource::<acacia_gpu::RenderTextureRegistry>()?;
            // CurrentRenderView carries a RenderTexture handle's raw bits,
            // as it does when the render driver resolves the same target.
            let handle = acacia_rhi::Handle::<acacia_gpu::RenderTexture>::from_bits(bits)
                .unwrap_or(acacia_rhi::Handle::PLACEHOLDER);
            let target = targets.get(handle)?;
            (target.width, target.height)
        }
        None => world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|target| (target.width, target.height))
            .or_else(|| {
                world
                    .get_resource::<acacia_render::ScreenSize>()
                    .map(|screen| (screen.width, screen.height))
            })?,
    };
    let mut viewports = HashMap::new();
    acacia_render::collect_camera_viewports(world, &mut viewports);
    let viewport = view
        .entity
        .and_then(|entity| viewports.get(&entity).copied())
        .unwrap_or_default()
        .pixel_rect(width.max(1), height.max(1));
    let half_width = viewport.width as f32 * 0.5;
    let half_height = viewport.height as f32 * 0.5;
    let pixels = Mat4::from_cols(
        glam::Vec4::new(half_width, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, -half_height, 0.0, 0.0),
        glam::Vec4::Z,
        glam::Vec4::new(
            viewport.x as f32 + half_width,
            viewport.y as f32 + half_height,
            0.0,
            1.0,
        ),
    );
    Some(pixels * matrix)
}

/// Register this crate's authored overlay feature constructors into `world`.
///
/// The registry-taking [`register_authored_feature_constructors`] stays the
/// shared convention for callers that already hold one; this is the door for a
/// plugin that holds only a world.
pub fn install_authored_feature_constructors(world: &mut World) {
    register_authored_feature_constructors(RenderFeatureConstructorRegistry::ensure_in(world));
}

/// Put world UI, camera UI and the screen overlay into the world's pipeline,
/// if it has one, and into the chain 2D cameras draw with.
///
/// A world assembled without a renderer simply has no pipeline, and the UI
/// still mounts, lays out and paints into its draw lists.
pub fn insert_ui_features(world: &mut World, overlay_target: &'static str) {
    if let Some(pipeline) = world.get_resource_mut::<AcaciaRenderPipeline>() {
        insert_ui_features_into(pipeline, overlay_target);
    }
    if world.get_resource::<CameraRenderers>().is_none() {
        world.insert_resource(CameraRenderers::default());
    }
    world
        .resource_mut::<CameraRenderers>()
        .register_kind_initializer(CameraSourceKind::Camera2D, insert_camera2d_ui_features);
}

fn insert_camera2d_ui_features(pipeline: &mut AcaciaRenderPipeline) {
    insert_ui_features_into(pipeline, FRAME_TARGET_GRAPH_OUTPUT);
}

fn insert_ui_features_into(pipeline: &mut AcaciaRenderPipeline, overlay_target: &'static str) {
    let depth = pipeline.has_feature("acacia::opaque") || pipeline.has_feature("acacia::gbuffer");
    let target = if pipeline.has_feature("acacia::composite") {
        "ldr"
    } else {
        overlay_target
    };
    for feature in [
        Box::new(AcaciaUIWorldSpaceFeature::new(target, depth)) as Box<dyn AcaciaRenderFeature>,
        Box::new(AcaciaUIScreenCameraTargetFeature::new(target, depth)),
    ] {
        if pipeline.has_feature(feature.id()) {
            continue;
        }
        let index = pipeline
            .feature_index("acacia::anti_aliasing")
            .or_else(|| pipeline.feature_index("acacia::composite"))
            .unwrap_or(pipeline.feature_count());
        pipeline.insert_feature(index, feature);
    }
    insert_overlay_feature_into(pipeline, overlay_target);
}

/// Where the overlay belongs relative to the pass that composites the frame.
///
/// Drawing to the graph output means drawing after the composite; drawing to a
/// target the composite consumes means drawing before it. With neither pass
/// present the overlay follows the tone map, and failing that it goes last.
pub(crate) fn insert_overlay_feature_into(pipeline: &mut AcaciaRenderPipeline, overlay_target: &'static str) {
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
        .or_else(|| pipeline.feature_index("acacia::tonemap").map(|index| index + 1))
        .unwrap_or(pipeline.feature_count());
    pipeline.insert_feature(idx, Box::new(AcaciaUIOverlayTargetFeature::new(overlay_target)));
}

#[cfg(test)]
#[path = "tests/renderer/mod.rs"]
mod tests;
