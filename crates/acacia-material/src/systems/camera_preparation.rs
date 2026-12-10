use super::*;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{CameraSourceKind, CurrentRenderCamera, CurrentViewHistory};

pub(super) fn prepare_camera_render_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    rebuild_visibility_for_camera(world, job);
    let _ = collect_draw_lists_for_camera(world, job);
    finalize_camera_draws(world);
}

pub(super) fn finalize_camera_draws(world: &mut acacia_ecs::World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    if world.get_resource::<DrawLists>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
    {
        let _ = flush_camera_uploads_for_job(world);
        return;
    }
    let gi_indices = crate::baked_indirect::gi_indices(world);
    crate::baked_indirect::set_static_gi(world, &gi_indices);
    let mut draw_lists = world.remove_resource::<DrawLists>().unwrap();
    draw_lists.sort();
    if let Some(mut table) = world.remove_resource::<InstanceTable>() {
        draw_lists.apply_gi_indices(&mut table, &gi_indices);
        world.insert_resource(table);
    }
    // Non-zero first_instance in indirect arguments needs the feature; without
    // it every entity draw goes direct with its slot as the instance range.
    if gpu.supports_multi_draw_indirect()
        && acacia_render3d::supports_indirect_first_instance(&gpu)
        && let Some(mut indirect) = world.remove_resource::<IndirectDrawBuffer>()
    {
        let mut buffers = world.remove_resource::<BufferStore>().unwrap();
        let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
        draw_lists.rebuild_indirect_draws(&mut indirect);
        let _ = indirect.upload(&gpu, &mut buffers, &mut uploads);
        world.insert_resource(buffers);
        world.insert_resource(uploads);
        world.insert_resource(indirect);
    }
    world.insert_resource(draw_lists);

    // Writes the static batches' lightmap rows and uploads every changed
    // table record, billboards facing this view included.
    acacia_render3d::upload_static_instance_batches_system(world);
    crate::gpu_driven_unlit::build_gpu_driven_unlit_batches(world);
    crate::gpu_driven_lit::build_gpu_driven_lit_batches(world);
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
        let Some((resolved, camera, transform)) = acacia_render3d::render_camera3d(world) else {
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
