use super::*;
use acacia_core::engine::ToGlam;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{CameraSourceKind, CurrentRenderCamera, CurrentViewHistory};

pub(crate) fn is_main_opaque_view(is_main: bool, is_capture: bool) -> bool {
    is_main && !is_capture
}

pub(super) fn prepare_camera_render_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let _ = collect_draw_lists_for_camera(world, job);
    finalize_camera_draws_for_view(world, Some(job));
}

pub(crate) fn finalize_camera_draws(world: &mut acacia_ecs::World) {
    finalize_camera_draws_for_view(world, None);
}

fn finalize_camera_draws_for_view(world: &mut acacia_ecs::World, job: Option<&CameraRenderJob>) {
    let is_main_view = is_main_opaque_view(
        job.is_none_or(|job| job.is_main),
        world.get_resource::<acacia_render3d::CaptureCamera3D>().is_some(),
    );
    if !is_main_view && let Some(mut batches) = world.get_resource_mut::<crate::opaque_batches::OpaqueBatches>() {
        batches.clear();
    }
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    if world.get_resource::<DrawLists>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
    {
        let _ = flush_camera_uploads_for_job(world);
        return;
    }
    let gi_indices = crate::baked_indirect::gi_indices(world);
    crate::baked_indirect::set_static_gi(world, &gi_indices);
    if let (Some(draw_lists), Some(mut table)) = (
        world.remove_resource::<DrawLists>(),
        world.remove_resource::<InstanceTable>(),
    ) {
        draw_lists.apply_gi_indices(&mut table, &gi_indices);
        world.insert_resource(table);
        world.insert_resource(draw_lists);
    }

    // Writes the static batches' lightmap rows and uploads any changed
    // table records.
    acacia_render3d::upload_static_instance_batches_system(world);
    if is_main_view {
        crate::opaque_batches::build_opaque_batches(world);
    } else if let Some(job) = job {
        let frustum = job.camera.frustum(&job.transform);
        crate::opaque_batches::build_gpu_culled_batches(
            world,
            &frustum,
            job.camera.culling_mask().value(),
            job.transform.position().to_glam(),
        );
    } else if let Some(mut batches) = world.get_resource_mut::<crate::opaque_batches::OpaqueBatches>() {
        batches.clear();
    }
    let _ = flush_camera_uploads_for_job(world);
}

/// Prepares each output a [`Camera3D`] draws: uploads the camera's uniforms
/// for the view the driver resolved for it, so the output draws through the
/// jittered projection when its pipeline resolves over frames, and its
/// passes read the previous frame's view-projection and jitter.
pub fn upload_output_camera_uniforms(world: &mut acacia_ecs::World) {
    let Some(entity) = world
        .get_resource::<CurrentRenderCamera>()
        .filter(|camera| camera.kind == Some(CameraSourceKind::Camera3D))
        .and_then(|camera| camera.entity)
    else {
        return;
    };
    let Some(view) = world
        .get_resource::<CurrentRenderView>()
        .map(|view| *view)
        .filter(|view| view.entity == Some(entity))
    else {
        return;
    };
    let pre_exposure = world
        .get_resource::<CurrentRenderCameraOutput>()
        .map_or(1.0, |output| output.pre_exposure);
    let frame_index = world
        .get_resource::<CurrentViewHistory>()
        .map_or(0, |history| history.frame_index());
    let uniforms = {
        let Some((resolved, camera, transform)) = acacia_render3d::render_camera_3d(world) else {
            return;
        };
        if resolved != entity {
            return;
        }
        camera_uniforms(&camera, &transform, pre_exposure, &view, frame_index)
    };
    if queue_camera_uniforms(world, &uniforms) {
        let _ = flush_camera_uploads_for_job(world);
    }
}
