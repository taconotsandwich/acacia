use super::*;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{CameraSourceKind, CurrentRenderCamera, CurrentViewHistory};

pub(super) fn prepare_camera_render_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    rebuild_visibility_for_camera(world, job);
    let _ = collect_draw_lists_for_camera(world, job);
    let _ = upload_instance_buffer_for_job(world);
    // Rebuild batches after this camera collects its visible draws. Their
    // compacted indices and matrices must describe this output, not the
    // primary camera's earlier PreRender collection.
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
        let (Some(camera), Some(transform)) = (
            world.get_component::<Camera3D>(entity),
            world.get_component::<GlobalTransform3D>(entity),
        ) else {
            return;
        };
        camera_uniforms(&camera, &transform, pre_exposure, &view, frame_index)
    };
    if queue_camera_uniforms(world, &uniforms) {
        let _ = flush_camera_uploads_for_job(world);
    }
}

fn upload_instance_buffer_for_job(world: &mut acacia_ecs::World) -> bool {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<InstanceBuffer>().is_none()
        || world.get_resource::<InstanceGpuBuffer>().is_none()
        || world.get_resource::<ModelBindGroupStore>().is_none()
    {
        return false;
    }

    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut model_groups = world.remove_resource::<ModelBindGroupStore>().unwrap();
    let mut gpu_buffer = world.remove_resource::<InstanceGpuBuffer>().unwrap();
    let result = {
        let gpu = world.resource::<GpuDevice>();
        let cpu_buffer = world.resource::<InstanceBuffer>();
        gpu_buffer
            .upload(&gpu, &mut buffers, &mut uploads, &cpu_buffer)
            .and_then(|_| {
                model_groups.rebind_instances(&gpu, &buffers, &mut bind_groups, gpu_buffer.buffer)
            })
    };
    world.insert_resource(buffers);
    world.insert_resource(uploads);
    world.insert_resource(bind_groups);
    world.insert_resource(gpu_buffer);
    world.insert_resource(model_groups);
    result.expect("failed to queue camera instance buffer upload");
    true
}
