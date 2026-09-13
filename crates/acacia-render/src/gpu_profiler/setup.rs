use acacia_ecs::{resource::Resource, World};
use acacia_gpu::GpuDevice;

use super::GpuProfiler;

struct SetupAttempted;
impl Resource for SetupAttempted {}

pub(crate) fn prepare_gpu_profiler(world: &mut World, gpu: &GpuDevice, enabled: bool) {
    if !enabled
        || gpu.is_device_lost()
        || world.get_resource::<GpuProfiler>().is_some()
        || world.get_resource::<SetupAttempted>().is_some()
    {
        return;
    }
    world.insert_resource(SetupAttempted);
    if let Some(profiler) = GpuProfiler::new(gpu) {
        world.insert_resource(profiler);
    }
}
