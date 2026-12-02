use std::collections::BTreeSet;

use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_shader::{ShaderVariantCache, VariantKey};

use super::ImmediateDrawGpu;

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
        let library = shaders.library();
        let Ok(line_pkg) = library.package(&VariantKey::new("gizmo_line", BTreeSet::new())) else {
            return;
        };
        let Ok(marker_pkg) = library.package(&VariantKey::new("gizmo_marker", BTreeSet::new())) else {
            return;
        };
        let Ok(solid_pkg) = library.package(&VariantKey::new("gizmo_solid", BTreeSet::new())) else {
            return;
        };
        let Ok(gpu_draw) = ImmediateDrawGpu::new(&gpu, line_pkg, marker_pkg, solid_pkg) else {
            return;
        };
        gpu_draw
    };
    world.insert_resource(gpu_draw);
}
