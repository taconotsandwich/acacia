//! What a frame renders for `Camera3D`: the kind's cameras, and the frame
//! steps their outputs read: receiver views, probe captures and environment
//! passes.

use super::*;
use acacia_ecs::World;
use acacia_render::{
    CameraRenderers, CameraSourceKind, FrameRenderViews, KindCameras, PlannedRenderView, RenderFrame,
    RenderOutputDescriptor, RenderOutputPreparers,
};

type FrameStepResult = Result<(), Box<dyn std::error::Error + Send + Sync>>;

/// Register the `Camera3D` cameras with [`CameraRenderers`], and their frame
/// steps with [`RenderOutputPreparers`], in the order they run.
pub(crate) fn register_camera_3d_frame(world: &mut World) {
    if world.get_resource::<CameraRenderers>().is_none() {
        world.insert_resource(CameraRenderers::default());
    }
    world.resource_mut::<CameraRenderers>().register_kind_cameras(
        CameraSourceKind::Camera3D,
        KindCameras::new(camera_3d_cameras, render_camera_3d),
    );
    let mut preparers = world.remove_resource::<RenderOutputPreparers>().unwrap_or_default();
    preparers.register_frame(prepare_receiver_views);
    preparers.register_frame(prepare_probe_captures);
    preparers.register_frame(prepare_environment_passes);
    preparers.register_before_cameras(render_probe_captures);
    world.insert_resource(preparers);
}

/// Each `Camera3D` job's output in render order, with its priority: an
/// overlay renders right after its base camera, at the base's priority.
pub(super) fn camera_3d_cameras(world: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    let mut base_priority = i32::MIN;
    camera_render_jobs(world)
        .into_iter()
        .map(|job| {
            if job.camera.render_type() == CameraRenderType::Base {
                base_priority = job.camera.priority();
            }
            let view = acacia_render3d::current_render_view_from_camera_3d(
                job.entity,
                &job.camera,
                &job.transform,
                job.settings.target_texture,
            );
            (base_priority, job.render_output(Some(view)))
        })
        .collect()
}

/// Prepare the draws of the `Camera3D` that `output` renders, then render it.
fn render_camera_3d(world: &mut World, frame: &mut RenderFrame<'_>, output: RenderOutputDescriptor) {
    if let Some(job) = CameraRenderJob::of_output(world, &output) {
        prepare_camera_render_job(world, &job);
        frame.render_output(world, output);
    }
}

fn zones(output: &RenderOutputDescriptor) -> Option<acacia_render::CurrentRenderZones> {
    output
        .zone_query()
        .cloned()
        .map(|query| acacia_render::CurrentRenderZones {
            query,
            anchor: output.zone_anchor(),
        })
}

fn retained_receiver(uniforms: &CameraUniforms, output: &RenderOutputDescriptor) -> PlannedRenderView {
    PlannedRenderView {
        camera_entity: output.camera_entity(),
        inverse_view_projection: Mat4::from_cols_array_2d(&uniforms.inv_view_proj),
        clip_margin: Vec2::ZERO,
        zones: zones(output),
        environment_effects: output.environment_effects(),
        capture: output.capture(),
    }
}

/// The views the frame's shadows fit: the default output's, from the camera
/// uniforms it keeps, and each `Camera3D`'s.
fn prepare_receiver_views(world: &mut World, outputs: &[RenderOutputDescriptor]) -> FrameStepResult {
    let mut receivers = Vec::new();
    for output in outputs {
        if output.kind().is_none() {
            if let Some(uniforms) = world
                .get_resource::<CameraUniformBuffer>()
                .and_then(|buffer| buffer.snapshot())
            {
                receivers.push(retained_receiver(&uniforms, output));
            }
            continue;
        }
        let (Some(camera_entity), Some(CameraSourceKind::Camera3D), Some(view)) =
            (output.camera_entity(), output.kind(), output.view())
        else {
            continue;
        };
        let (width, height) =
            acacia_render::output_render_extent(world, output).ok_or("planned camera render target is unavailable")?;
        receivers.push(PlannedRenderView {
            camera_entity: Some(camera_entity),
            inverse_view_projection: view.unjittered_view_projection.inverse(),
            clip_margin: Vec2::new(1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32),
            zones: zones(output),
            environment_effects: output.environment_effects(),
            capture: false,
        });
    }
    world.insert_resource(FrameRenderViews(receivers));
    Ok(())
}

/// Plan this frame's reflection probe captures, whose faces are receiver
/// views too.
fn prepare_probe_captures(world: &mut World, _: &[RenderOutputDescriptor]) -> FrameStepResult {
    crate::reflections::realtime::plan_frame_capture(world);
    Ok(())
}

/// Render the planned probe captures, which the camera outputs sample.
fn render_probe_captures(world: &mut World, frame: &mut RenderFrame<'_>) {
    crate::reflections::realtime::render_frame_capture(world, frame);
}

fn prepare_environment_passes(world: &mut World, _: &[RenderOutputDescriptor]) -> FrameStepResult {
    let environment = world
        .get_resource::<acacia_render3d::EnvironmentPasses>()
        .map(|passes| passes.0.clone());
    if let Some(environment) = environment {
        environment.prepare_frame(world).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/systems/frame_plan.rs"]
mod tests;
