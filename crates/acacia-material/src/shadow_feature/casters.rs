use std::ops::Range;

use super::*;
use acacia_core::Frustum;

use crate::draw::DrawCommand;
use crate::material::AlphaMode;

/// Geometry eligible for light views, retained for the whole frame. Camera
/// collection and its indirect argument buffers may change between outputs.
#[derive(Default)]
pub struct ShadowCasters {
    draws: Vec<ShadowCaster>,
}

impl Resource for ShadowCasters {}

struct ShadowCaster {
    vertex_buffer: GpuBufferId,
    index_buffer: GpuBufferId,
    index_count: u32,
    /// The caster's instance table slots.
    instances: Range<u32>,
    bounds_center: Vec3,
    bounds_radius: f32,
}

impl ShadowCasters {
    pub(crate) fn clear(&mut self) {
        self.draws.clear();
    }

    pub(crate) fn capture(&mut self, command: &DrawCommand) {
        // Forward and transmissive built-ins declare their depth policy with
        // SHADOW. Alpha-blended surfaces do not cast opaque map shadows.
        // Authored surface pipelines have no compiled light-view phase and
        // never enter this built-in geometry path.
        if !command.casts_shadows
            || !command.material_passes.contains(MaterialPassMask::SHADOW)
            || matches!(command.alpha_mode, AlphaMode::Blend)
        {
            return;
        }
        self.draws.push(ShadowCaster {
            vertex_buffer: command.vertex_buffer(),
            index_buffer: command.gpu_mesh.index_buffer,
            index_count: command.gpu_mesh.index_count,
            instances: command.instance_range(),
            bounds_center: command.bounds_center,
            bounds_radius: command.bounds_radius,
        });
    }

    pub(super) fn is_empty(&self) -> bool {
        self.draws.is_empty()
    }
}

pub(super) fn draw_shadow_casters(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    casters: &ShadowCasters,
    res: &RenderResources<'_>,
    pipeline: &acacia_gpu::api::RenderPipeline,
    instances: &acacia_gpu::api::BindGroup,
    views: impl IntoIterator<Item = Mat4>,
) {
    let frusta: Vec<_> = views.into_iter().map(Frustum::from_view_proj).collect();
    pass.set_pipeline(pipeline);
    pass.set_bind_group(1, instances, &[]);
    for command in &casters.draws {
        if !frusta
            .iter()
            .any(|view| view.contains_sphere(command.bounds_center, command.bounds_radius))
        {
            continue;
        }
        let Ok(vertices) = res.buffers.get(command.vertex_buffer) else {
            continue;
        };
        let Ok(indices) = res.buffers.get(command.index_buffer) else {
            continue;
        };
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), acacia_rhi::IndexFormat::Uint32);
        pass.draw_indexed(0..command.index_count, 0, command.instances.clone());
    }
}
