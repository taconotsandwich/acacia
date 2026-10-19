//! One render job per active `Camera2D`, ordered as `Camera3D` jobs are:
//! lowest priority first, so the active camera renders last.

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform2D, World};
use acacia_render::{
    drive_render_pipeline, CameraClearMode, CameraSourceKind, CameraViewport, CameraViewportPixels,
    CurrentRenderView, PlannedOutput, RenderOutputDescriptor, RenderPipelineFrame,
};

use crate::camera2d::{camera2d_target_size, Camera2D, PixelsPerUnit};
use crate::camera_selection::{
    camera2d_job, compare_camera2d_candidates, output_color_scale, render2d_view,
    ExclusiveCamera2D, Render2DView, RenderCamera2D,
};
use crate::frame_prep::{prepare_sprite_frame, PreparedRender2DView, SpritePreparedFrame};
use crate::render_feature::{PrepareRenderDraws2D, RenderDrawRegistry2D};
use crate::view_uniform::{
    prepare_sprite_view_uniform, prepare_world_sprite_view_uniform, rescale_sprite_view_uniform,
    sprite_view_data,
};

/// Every active `Camera2D` with a transform that an [`ExclusiveCamera2D`]
/// admits, in render order.
pub fn camera2d_render_jobs(world: &World) -> Vec<RenderCamera2D> {
    let exclusive = ExclusiveCamera2D::of(world);
    let mut jobs = Vec::new();
    world.query_each::<(Entity, &Camera2D, &GlobalTransform2D), Active, ()>(
        |(entity, camera, transform)| {
            if ExclusiveCamera2D::admits(exclusive.as_ref(), entity)
                && acacia_render::render_texture_asset::render_texture_ready::<Camera2D>(
                    world, entity,
                )
            {
                jobs.push(RenderCamera2D {
                    entity,
                    camera: *camera,
                    transform: *transform,
                });
            }
        },
    );
    jobs.sort_by(|left, right| {
        compare_camera2d_candidates(left.entity, &left.camera, right.entity, &right.camera)
    });
    jobs
}

/// 2D has no skybox, so a `Skybox` camera clears with its background.
pub(crate) fn camera2d_clears_color(camera: &Camera2D) -> bool {
    matches!(
        camera.clear_mode(),
        CameraClearMode::SolidColor | CameraClearMode::Sky
    )
}

pub(crate) fn camera2d_render_output(
    camera: &RenderCamera2D,
    is_main: bool,
    first_on_target: bool,
    view: CurrentRenderView,
) -> RenderOutputDescriptor {
    let clears_color = camera2d_clears_color(&camera.camera);
    let clear_mode = match camera.camera.clear_mode() {
        CameraClearMode::Sky => CameraClearMode::SolidColor,
        mode => mode,
    };
    // The first camera on a target clears all of it, so pixels no camera
    // covers hold its background rather than the previous frame.
    let viewport = if clears_color && first_on_target {
        CameraViewport::FULL
    } else {
        camera.camera.viewport().sanitized()
    };
    let [r, g, b, a] = camera.camera.background_color;
    let planned = camera2d_planned_output(camera);
    RenderOutputDescriptor {
        camera_entity: planned.camera_entity,
        is_main_camera: is_main,
        viewport,
        clear_mode,
        color_clear: clears_color.then_some(acacia_gpu::api::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: a as f64,
        }),
        clear_depth: clear_mode != CameraClearMode::DontClear,
        draws_sky: false,
        environment_effects: acacia_render::camera::EnvironmentEffects::NONE,
        exposure_multiplier: 1.0,
        target_texture: planned.target_texture,
        view: Some(view),
        renderer: planned.renderer,
        kind: planned.kind,
        culling_mask: camera.camera.culling_mask,
        zone_point: Some(acacia_render::ZonePoint::Point2D(camera.transform.position)),
        zone_layers: camera.camera.zone_layers,
        capture: false,
    }
}

/// The output `camera`'s job renders, as a frame plans it.
pub(crate) fn camera2d_planned_output(camera: &RenderCamera2D) -> PlannedOutput {
    PlannedOutput {
        camera_entity: Some(camera.entity),
        target_texture: (camera.camera.target_texture != 0).then_some(camera.camera.target_texture),
        viewport: camera.camera.viewport().sanitized(),
        renderer: camera.camera.renderer.asset(),
        kind: Some(CameraSourceKind::Camera2D),
        capture: false,
    }
}

/// The pixels a camera draws in its pass target. A pass writing the output
/// draws in the camera's viewport on it; an intermediate target holds only
/// `native`, the output rect the job renders, at the target's size.
pub(crate) fn camera2d_pass_rect(
    camera: CameraViewportPixels,
    native: (u32, u32, u32, u32),
    target: Option<(u32, u32)>,
) -> Option<CameraViewportPixels> {
    let Some((target_width, target_height)) = target else {
        return (camera.width > 0 && camera.height > 0).then_some(camera);
    };
    // Clip one axis of the camera to the native span, then scale it to the
    // target.
    let axis = |start: u32, size: u32, (origin, span): (u32, u32), target: u32| {
        let low = start.saturating_sub(origin).min(span);
        let high = (start + size).saturating_sub(origin).min(span);
        let scale = target as f64 / span.max(1) as f64;
        let low = ((low as f64 * scale).floor() as u32).min(target);
        let high = ((high as f64 * scale).ceil() as u32).min(target);
        (low, high.saturating_sub(low))
    };
    let (x, width) = axis(camera.x, camera.width, (native.0, native.2), target_width);
    let (y, height) = axis(camera.y, camera.height, (native.1, native.3), target_height);
    (width > 0 && height > 0).then_some(CameraViewportPixels {
        x,
        y,
        width,
        height,
    })
}

/// Prepare the view, sprites and contributed draws for `camera`, replacing
/// what `PreRender` prepared for the active camera.
pub fn prepare_camera2d_job(world: &mut World, camera: &RenderCamera2D) {
    prepare_sprite_view_uniform(world, Some(camera), output_color_scale(world));
    prepare_sprite_frame(world, Some(&Render2DView::Camera2D(*camera)));
    let hooks: Vec<PrepareRenderDraws2D> = world
        .get_resource::<RenderDrawRegistry2D>()
        .map(|registry| {
            registry
                .iter()
                .filter_map(|contributor| contributor.prepare())
                .collect()
        })
        .unwrap_or_default();
    for prepare in hooks {
        prepare(world, camera);
    }
}

/// Prepare what the 2D layer draws in the output being rendered, unless it
/// was last prepared for the same view; then rescale its colours for this
/// output and count its sprites among the frame total. Registered as a
/// [`acacia_render::PrepareRenderOutput`].
pub(crate) fn prepare_render2d_output(world: &mut World) {
    let Some(view) = render2d_view(world) else {
        return;
    };
    let prepared = world
        .get_resource::<PreparedRender2DView>()
        .is_some_and(|prepared| prepared.0 == Some(view));
    match view {
        Render2DView::Camera2D(camera) if prepared => {
            rescale_sprite_view_uniform(world, &camera, output_color_scale(world));
        }
        _ if prepared => {}
        Render2DView::Camera2D(camera) => prepare_camera2d_job(world, &camera),
        Render2DView::World3D {
            view_projection,
            color_scale,
            ..
        } => {
            prepare_world_sprite_view_uniform(world, view_projection, color_scale);
            prepare_sprite_frame(world, Some(&view));
        }
    }
    if let Some(frame) = world.get_resource_mut::<SpritePreparedFrame>() {
        frame.frame_sprites += frame.sprites.len();
    }
}

/// `Render` system for 2D compositions: renders each active `Camera2D` as its
/// own job, or the pipeline once with the default output when there is none.
pub fn render2d_pipeline_system(world: &mut World) {
    drive_render_pipeline(world, |world, frame| {
        let jobs = camera2d_render_jobs(world);
        if jobs.is_empty() {
            frame.render_output(world, RenderOutputDescriptor::default());
            return;
        }
        frame.plan(world, jobs.iter().map(camera2d_planned_output));
        let last = jobs.len() - 1;
        for (index, job) in jobs.iter().enumerate() {
            render_camera2d_job(world, frame, job, index == last);
        }
    });
}

/// The active `Camera2D`s and their priorities, in render order, for a
/// composition whose render system belongs to another camera kind.
pub(crate) fn interleaved_camera2d_jobs(world: &World) -> Vec<(Entity, i32)> {
    camera2d_render_jobs(world)
        .into_iter()
        .map(|job| (job.entity, job.camera.priority))
        .collect()
}

/// The output `entity`'s job renders in another kind's frame.
pub(crate) fn plan_interleaved_camera2d(world: &World, entity: Entity) -> Option<PlannedOutput> {
    camera2d_job(world, entity)
        .as_ref()
        .map(camera2d_planned_output)
}

/// Render `entity`'s job in another kind's frame.
pub(crate) fn render_interleaved_camera2d(
    world: &mut World,
    frame: &mut RenderPipelineFrame<'_>,
    entity: Entity,
) {
    if let Some(job) = camera2d_job(world, entity) {
        render_camera2d_job(world, frame, &job, false);
    }
}

/// Render `job`, clearing all of its target when it is the first output
/// there.
fn render_camera2d_job(
    world: &mut World,
    frame: &mut RenderPipelineFrame<'_>,
    job: &RenderCamera2D,
    is_main: bool,
) {
    let target = (job.camera.target_texture != 0).then_some(job.camera.target_texture);
    let first_on_target = !frame.has_drawn(target);
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let size = camera2d_target_size(world, &job.camera);
    let (view, _) = sprite_view_data(job, &size, &ppu);
    frame.render_output(
        world,
        camera2d_render_output(job, is_main, first_on_target, view),
    );
}

#[cfg(test)]
#[path = "tests/camera_jobs/mod.rs"]
mod tests;
