use super::*;

pub(super) fn prepare_camera_render_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let _ = upload_camera_uniforms_for_job(world, job);
    rebuild_visibility_for_camera(world, job);
    let _ = collect_draw_lists_for_camera(world, job);
    let _ = upload_instance_buffer_for_job(world);
    let _ = flush_camera_uploads_for_job(world);
}

fn upload_instance_buffer_for_job(world: &mut acacia_ecs::World) -> bool {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<InstanceBuffer>().is_none()
        || world.get_resource::<InstanceGpuBuffer>().is_none()
    {
        return false;
    }

    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut gpu_buffer = world.remove_resource::<InstanceGpuBuffer>().unwrap();
    let result = {
        let gpu = world.resource::<GpuDevice>();
        let cpu_buffer = world.resource::<InstanceBuffer>();
        gpu_buffer.upload(
            &gpu,
            &mut buffers,
            &mut uploads,
            &mut bind_groups,
            &cpu_buffer,
        )
    };
    world.insert_resource(buffers);
    world.insert_resource(uploads);
    world.insert_resource(bind_groups);
    world.insert_resource(gpu_buffer);
    result.expect("failed to queue camera instance buffer upload");
    true
}
