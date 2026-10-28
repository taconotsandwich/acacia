use super::*;
use acacia_render::{
    FrameRenderViews, InterleavedCameraJobs, PlannedOutput, PlannedRenderView,
    RenderOutputDescriptor, RenderPipelineFrame,
};

pub(super) struct FramePlan {
    interleaved: Option<InterleavedCameraJobs>,
    default_output: Option<RenderOutputDescriptor>,
    jobs: Vec<(FrameJob, Option<RenderOutputDescriptor>)>,
    outputs: Vec<PlannedOutput>,
    captures: Option<crate::reflections::realtime::CapturePlan>,
}

fn zones(output: &RenderOutputDescriptor) -> Option<acacia_render::CurrentRenderZones> {
    output
        .zone_point
        .map(|point| acacia_render::CurrentRenderZones {
            point,
            layers: output.zone_layers,
        })
}

fn retained_receiver(
    uniforms: &CameraUniforms,
    output: &RenderOutputDescriptor,
) -> PlannedRenderView {
    PlannedRenderView {
        camera_entity: output.camera_entity,
        inverse_view_projection: Mat4::from_cols_array_2d(&uniforms.inv_view_proj),
        clip_margin: Vec2::ZERO,
        zones: zones(output),
        environment_effects: output.environment_effects,
        capture: output.capture,
    }
}

pub(super) fn prepare(world: &mut acacia_ecs::World) -> Result<FramePlan, String> {
    let interleaved = world
        .get_resource::<InterleavedCameraJobs>()
        .map(|jobs| *jobs);
    let cameras = camera_render_jobs(world);
    let default_output = cameras
        .is_empty()
        .then(|| active_camera_settings(world).render_output(None, true, None));
    let others = interleaved
        .map(|jobs| (jobs.cameras)(world))
        .unwrap_or_default();
    let selected = frame_jobs(cameras, others);
    let mut outputs: Vec<_> = default_output.iter().map(PlannedOutput::from).collect();
    let mut receivers = Vec::new();
    if let (Some(output), Some(uniforms)) = (
        default_output.as_ref(),
        world
            .get_resource::<CameraUniformBuffer>()
            .and_then(|buffer| buffer.snapshot()),
    ) {
        receivers.push(retained_receiver(&uniforms, output));
    }
    let mut jobs = Vec::with_capacity(selected.len());
    for job in selected {
        let output = match (&job, interleaved) {
            (FrameJob::Camera3D(job), _) => {
                let view = acacia_render3d::current_render_view_from_camera3d(
                    job.entity,
                    &job.camera,
                    &job.transform,
                );
                let output = job.render_output(Some(view));
                let (width, height) = acacia_render::output_render_extent(world, &output)
                    .ok_or("planned camera render target is unavailable")?;
                receivers.push(PlannedRenderView {
                    camera_entity: Some(job.entity),
                    inverse_view_projection: view.unjittered_view_projection.inverse(),
                    clip_margin: Vec2::new(1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32),
                    zones: zones(&output),
                    environment_effects: output.environment_effects,
                    capture: false,
                });
                outputs.push(PlannedOutput::from(&output));
                Some(output)
            }
            (FrameJob::Interleaved(entity), Some(interleaved)) => {
                outputs.extend((interleaved.plan)(world, *entity));
                None
            }
            (FrameJob::Interleaved(_), None) => None,
        };
        jobs.push((job, output));
    }
    let captures = crate::reflections::realtime::plan_capture(world);
    if let Some(captures) = &captures {
        receivers.extend(captures.views());
    }
    world.insert_resource(FrameRenderViews(receivers));
    let environment = world
        .get_resource::<acacia_render3d::EnvironmentPasses>()
        .map(|passes| passes.0.clone());
    if let Some(environment) = environment {
        environment.prepare_frame(world)?;
    }
    Ok(FramePlan {
        interleaved,
        default_output,
        jobs,
        outputs,
        captures,
    })
}

pub(super) fn render(
    world: &mut acacia_ecs::World,
    frame: &mut RenderPipelineFrame<'_>,
    plan: FramePlan,
) {
    frame.plan(world, plan.outputs);
    crate::reflections::realtime::capture(world, frame, plan.captures);
    if let Some(output) = plan.default_output {
        frame.render_output(world, output);
    }
    for (job, output) in plan.jobs {
        match (job, plan.interleaved) {
            (FrameJob::Camera3D(job), _) => {
                prepare_camera_render_job(world, &job);
                frame.render_output(world, output.expect("a retained camera job has its output"));
            }
            (FrameJob::Interleaved(entity), Some(interleaved)) => {
                (interleaved.render)(world, frame, entity);
            }
            (FrameJob::Interleaved(_), None) => {}
        }
    }
}

#[cfg(test)]
#[path = "../tests/systems/frame_plan.rs"]
mod tests;
