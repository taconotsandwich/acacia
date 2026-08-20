use acacia_ecs::{ResMut, World};
use acacia_gpu::GpuDevice;
use acacia_shader::{ShaderVariantCache, VariantKey};
use std::collections::BTreeSet;

use super::{ImmediateDrawGpu, ImmediateDrawQueue};

pub fn prepare_immediate_draw_gpu(world: &mut World) {
    if world.get_resource::<ImmediateDrawGpu>().is_some() {
        return;
    }
    let gpu_draw = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
            return;
        };
        let key = VariantKey::new("immediate", BTreeSet::new());
        let Ok(package) = shaders.library().package(&key) else {
            return;
        };
        let Ok(gpu_draw) = ImmediateDrawGpu::new(&gpu, package) else {
            return;
        };
        gpu_draw
    };
    world.insert_resource(gpu_draw);
}

pub fn clear_immediate_draw_queue(mut queue: ResMut<ImmediateDrawQueue>) {
    queue.clear();
}
