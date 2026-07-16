use acacia_ecs::{ResMut, World};
use acacia_gpu::GpuDevice;

use super::{ImmediateDrawGpu, ImmediateDrawQueue};

pub fn prepare_immediate_draw_gpu(world: &mut World) {
    if world.get_resource::<ImmediateDrawGpu>().is_some() {
        return;
    }
    let gpu_draw = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        ImmediateDrawGpu::new(gpu)
    };
    world.insert_resource(gpu_draw);
}

pub fn clear_immediate_draw_queue(mut queue: ResMut<ImmediateDrawQueue>) {
    queue.clear();
}
