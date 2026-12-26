use std::sync::Arc;

use acacia_ecs::world::World;
use acacia_gpu::GpuDevice;
use acacia_shader::ShaderVariantCache;
use bytemuck::Zeroable;

use crate::render_gpu::state::GpuParticleState;

use super::registry::VfxViewRegistry;
use super::resources::VfxRenderResources;
use super::scratch::VfxInstancePrepScratch;
use super::targets::VfxViewUniform;
use super::view::{VfxViewBuffer, VfxViewEntry, target_formats, upload_view};

/// Build [`VfxRenderResources`] lazily or when the output format changes.
/// Silent no-op without a `GpuDevice`.
pub fn prepare_vfx_render_resources_system(world: &mut World) {
    let (color_format, depth_format, sample_count) = target_formats(world);

    if let Some(existing) = world.get_resource::<VfxRenderResources>()
        && existing.matches(color_format, depth_format, sample_count)
    {
        return;
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    match VfxRenderResources::new(&gpu, &shaders, color_format, depth_format, sample_count) {
        Ok(resources) => world.insert_resource(resources),
        Err(error) => tracing::error!(%error, "failed to initialize VFX render resources"),
    }
}

/// Write particle view uniforms for the output being prepared. Creates
/// [`VfxViewBuffer`] once [`VfxRenderResources`] is ready.
pub fn prepare_vfx_view_uniform_system(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(layout) = world
        .get_resource::<VfxRenderResources>()
        .map(|resources| resources.view_bgl.clone())
    else {
        return;
    };
    let mut view = world
        .remove_resource::<VfxViewBuffer>()
        .filter(|view| view.layout == layout)
        .unwrap_or_else(|| VfxViewBuffer::new(&layout));
    if let Some(registry) = world.get_resource::<VfxViewRegistry>() {
        for registered in &registry.entries {
            let entry = view
                .entries
                .entry(registered.dimension)
                .or_insert_with(|| VfxViewEntry {
                    buffer: acacia_gpu::StreamedBuffer::new(
                        "acacia.particles.view_uniform",
                        acacia_rhi::BufferUsages::UNIFORM,
                    ),
                    output_buffer: acacia_gpu::StreamedBuffer::new(
                        "acacia.particles.output_view_uniform",
                        acacia_rhi::BufferUsages::UNIFORM,
                    ),
                    uniform: VfxViewUniform::zeroed(),
                    bind_group: None,
                });
            let uniform = (registered.descriptor.uniform)(world)
                .or_else(|| entry.bind_group.is_none().then(VfxViewUniform::zeroed));
            if let Some(uniform) = uniform {
                entry.uniform = uniform;
                match upload_view(&gpu, &entry.buffer, &layout, &uniform) {
                    Ok(group) => entry.bind_group = Some(group),
                    Err(error) => tracing::warn!(%error, "failed to update VFX view buffer"),
                }
            }
        }
    }
    world.insert_resource(view);
}

/// Stage this output's drawn particle pools from [`GpuDrawList`], ensure the
/// `draw_gpu.wgsl` pipelines exist, and upload the per-emitter draw uniform ring.
pub fn prepare_vfx_instances_system(world: &mut World) {
    if world.get_resource::<VfxRenderResources>().is_none() {
        return;
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };

    let mut scratch = world.remove_resource::<VfxInstancePrepScratch>().unwrap_or_default();
    scratch.begin_frame();
    if let Some(registry) = world.get_resource::<VfxViewRegistry>() {
        for view in &registry.entries {
            (view.stage)(world, &mut scratch, view);
        }
    }

    let mut resources = world
        .remove_resource::<VfxRenderResources>()
        .expect("VfxRenderResources confirmed present above");
    if !scratch.gpu.is_empty()
        && let Some(shaders) = world
            .get_resource::<ShaderVariantCache>()
            .map(|cache| Arc::clone(cache.library()))
        && let Some(state) = world.get_resource::<GpuParticleState>()
    {
        resources.ensure_gpu_pipelines(&gpu, &shaders, state.draw_layout());
    }
    resources.set_gpu_draws(&scratch.gpu);
    if !scratch.gpu.is_empty() {
        resources.set_draw_order(&gpu, &scratch.draw_order());
    } else {
        resources.draw_order.clear();
    }
    world.insert_resource(resources);
    world.insert_resource(scratch);
}
