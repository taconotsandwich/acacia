use acacia_ecs::{Resource, World};
use acacia_gpu::{
    BufferDescriptor, BufferHandle, BufferStore, BufferUsages, FrameUploadBatch, GpuDevice,
};

use super::DiffusionProfileTable;
use crate::upload_snapshot::UploadSnapshot;

/// The one uniform-buffer projection of the stable CPU profile table.
pub(crate) struct DiffusionProfileGpu {
    pub(crate) buffer: BufferHandle,
    snapshot: UploadSnapshot,
}

impl Resource for DiffusionProfileGpu {}

pub(super) fn upload_profiles(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
    {
        return;
    }
    let data = world.resource::<DiffusionProfileTable>().gpu_profiles();
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    let mut table = world
        .remove_resource::<DiffusionProfileGpu>()
        .unwrap_or_else(|| DiffusionProfileGpu {
            buffer: buffers.create(
                &gpu,
                &BufferDescriptor {
                    label: "diffusion_profiles",
                    size: std::mem::size_of_val(&data) as u64,
                    usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                },
            ),
            snapshot: UploadSnapshot::default(),
        });
    table
        .snapshot
        .queue_if_changed(
            &mut uploads,
            &buffers,
            table.buffer,
            0,
            bytemuck::cast_slice(&data),
        )
        .expect("diffusion profile table upload");
    world.insert_resource(table);
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(uploads);
}
