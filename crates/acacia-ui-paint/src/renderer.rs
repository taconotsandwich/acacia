//! World-space UI placement math, raster pixel metrics, and UI render feature
//! registration onto `acacia-render` pipelines.

use std::collections::HashMap;

use acacia_core::Entity;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{
    AcaciaRenderer, CameraRenderers, CameraSourceKind, CurrentRenderView, FRAME_TARGET_GRAPH_OUTPUT, RenderViewSpace,
};
use glam::{Mat4, Quat, Vec3};

use crate::authored_features::register_authored_feature_constructors;
use crate::feature::{AcaciaUIOverlayTargetFeature, AcaciaUIScreenCameraTargetFeature, AcaciaUIWorldSpaceFeature};

/// Where a world-space canvas on `placement` sits in the world `view` draws:
/// on its 3D transform in a 3D view, and on its 2D transform at z = 0 in a 2D
/// view or on a 2D node a 3D view sees. A canvas facing the camera takes the
/// view's rotation instead of its own.
pub fn ui_canvas_world_transform(
    world: &World,
    placement: Entity,
    face_camera: bool,
    view: &CurrentRenderView,
) -> Option<Mat4> {
    let placed_3d = (view.space == RenderViewSpace::World3D)
        .then(|| placement_3d(world, placement))
        .flatten();
    let (scale, rotation, position) = placed_3d.or_else(|| placement_2d(world, placement))?;
    let rotation = match (face_camera, view.space) {
        (false, _) => rotation,
        (true, RenderViewSpace::World3D) => view.camera_rotation,
        (true, RenderViewSpace::World2D) => Quat::IDENTITY,
    };
    Some(Mat4::from_scale_rotation_translation(scale, rotation, position))
}

#[cfg(feature = "dimension-3d")]
fn placement_3d(world: &World, placement: Entity) -> Option<(Vec3, Quat, Vec3)> {
    let transform = world.get_component::<acacia_ecs::WorldTransform3D>(placement)?;
    Some((
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    ))
}

#[cfg(not(feature = "dimension-3d"))]
fn placement_3d(_world: &World, _placement: Entity) -> Option<(Vec3, Quat, Vec3)> {
    None
}

#[cfg(feature = "dimension-2d")]
fn placement_2d(world: &World, placement: Entity) -> Option<(Vec3, Quat, Vec3)> {
    let transform = world.get_component::<acacia_ecs::WorldTransform2D>(placement)?;
    Some((
        Vec3::new(transform.scale().x, transform.scale().y, 1.0),
        Quat::from_rotation_z(transform.rotation()),
        Vec3::new(transform.position().x, transform.position().y, 0.0),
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
            let targets = world.get_resource::<acacia_gpu::RuntimeRenderTextureRegistry>()?;
            // CurrentRenderView carries a render texture handle's raw bits,
            // as it does when the render driver resolves the same target.
            let handle = acacia_rhi::Handle::<acacia_gpu::RuntimeRenderTextureEntry>::from_bits(bits)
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
                    .map(|screen| (screen.width(), screen.height()))
            })?,
    };
    let mut viewports = HashMap::new();
    acacia_render::collect_camera_viewports(world, &mut viewports);
    let viewport = acacia_render::engine::viewport_pixel_rect(
        view.entity
            .and_then(|entity| viewports.get(&entity).copied())
            .unwrap_or_default(),
        width.max(1),
        height.max(1),
    );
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
    register_authored_feature_constructors(&mut RenderFeatureConstructorRegistry::ensure_in(world));
}

/// Put world UI, camera UI and the screen overlay into the world's pipeline,
/// if it has one, and register the `Camera2D` kind initializer and baseline
/// hook so target and depth selection settle once every render plugin has
/// registered.
///
/// A world assembled without a renderer simply has no pipeline, and the UI
/// still mounts, lays out and paints into its draw lists.
pub fn insert_ui_features(world: &mut World, overlay_target: &'static str) {
    if let Some(mut pipeline) = world.get_resource_mut::<AcaciaRenderer>() {
        insert_ui_features_into(&mut pipeline, overlay_target);
    }
    if world.get_resource::<CameraRenderers>().is_none() {
        world.insert_resource(CameraRenderers::default());
    }
    let mut renderers = world.resource_mut::<CameraRenderers>();
    renderers.register_kind_initializer(CameraSourceKind::Camera2D, insert_camera2d_ui_features);
    renderers.register_baseline_hook(reconcile_ui_features);
}

fn insert_camera2d_ui_features(pipeline: &mut AcaciaRenderer) {
    insert_ui_features_into(pipeline, FRAME_TARGET_GRAPH_OUTPUT);
}

fn insert_ui_features_into(pipeline: &mut AcaciaRenderer, overlay_target: &'static str) {
    insert_overlay_feature_into(pipeline, overlay_target);
    reconcile_ui_features_with_target(pipeline, Some(overlay_target));
}

/// Reconcile `acacia::ui_world_space`, `acacia::ui_screen_camera` and
/// `acacia::ui_overlay` against the full set of registered pipeline features
/// when assembly builds the baseline, so plugin registration order cannot pin
/// UI features to the wrong target or depth slot.
fn reconcile_ui_features(pipeline: &mut AcaciaRenderer) {
    let overlay_target = existing_overlay_target(pipeline);
    if overlay_target.is_none() && !pipeline.has_feature("acacia::ui_overlay") {
        let depth = pipeline.has_feature("acacia::opaque") || pipeline.has_feature("acacia::gbuffer");
        let default_overlay = if depth { "ldr" } else { FRAME_TARGET_GRAPH_OUTPUT };
        insert_overlay_feature_into(pipeline, default_overlay);
        reconcile_ui_features_with_target(pipeline, Some(default_overlay));
        return;
    }
    reconcile_ui_features_with_target(pipeline, overlay_target);
}

fn existing_overlay_target(pipeline: &AcaciaRenderer) -> Option<&'static str> {
    let overlay = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == "acacia::ui_overlay")?;
    match overlay.produces.as_slice() {
        [acacia_render::PipelineSlot::Color(name)] if name == "ldr" => Some("ldr"),
        [acacia_render::PipelineSlot::Color(name)] if name == FRAME_TARGET_GRAPH_OUTPUT => {
            Some(FRAME_TARGET_GRAPH_OUTPUT)
        }
        _ => None,
    }
}

fn reconcile_ui_features_with_target(pipeline: &mut AcaciaRenderer, overlay_target: Option<&'static str>) {
    let depth = pipeline.has_feature("acacia::opaque") || pipeline.has_feature("acacia::gbuffer");
    let target = if pipeline.has_feature("acacia::composite") {
        Some("ldr")
    } else {
        overlay_target
    };
    let Some(target) = target else {
        return;
    };
    let info = pipeline.feature_info();
    for feature in [
        Box::new(AcaciaUIWorldSpaceFeature::new(target, depth)) as Box<dyn acacia_render::engine::NativeRenderFeature>,
        Box::new(AcaciaUIScreenCameraTargetFeature::new(target, depth)),
    ] {
        let id = feature.id();
        let existing = info.iter().find(|entry| entry.id == id);
        let matches =
            existing.is_some_and(|entry| entry.requires == feature.requires() && entry.event == feature.event());
        if !matches {
            let enabled = existing.is_none_or(|entry| entry.enabled);
            pipeline.remove_feature(id);
            pipeline.add_feature_enabled(feature, enabled);
        }
    }
}

/// Add the screen overlay drawing into `overlay_target`, unless the pipeline
/// has one. Its event follows the target: before the composite into `ldr`,
/// after it into the graph output.
pub(crate) fn insert_overlay_feature_into(pipeline: &mut AcaciaRenderer, overlay_target: &'static str) {
    if !pipeline.has_feature("acacia::ui_overlay") {
        pipeline.add_feature(Box::new(AcaciaUIOverlayTargetFeature::new(overlay_target)));
    }
}

#[cfg(test)]
#[path = "tests/renderer/mod.rs"]
mod tests;
