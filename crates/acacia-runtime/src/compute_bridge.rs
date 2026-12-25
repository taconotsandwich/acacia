//! Bridges `acacia_gpu`'s compute shader and buffer registries into
//! `acacia_render::engine::RenderGraphComputeBridge`.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::compute_shader::dispatch::{GraphComputeOverrides, record_compute_dispatch_into_pass};
use acacia_gpu::{
    BufferStore, ComputeBufferHandle, ComputeBufferRegistry, ComputeShaderHandle, ComputeShaderRegistry, GpuBufferId,
    GpuDevice, RenderTextureRegistry, RuntimeTextureRegistry, ShaderModuleStore,
};
use acacia_render::engine::{
    ComputePassContext, RenderGraphComputeBackend, RenderGraphComputeBridge, RenderGraphComputeInvocation,
    RenderResources,
};

struct GpuComputeBridgeBackend;

impl RenderGraphComputeBackend for GpuComputeBridgeBackend {
    fn ensure_gpu_buffer(
        &self,
        world: &mut World,
        handle_bits: u64,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuBufferId> {
        let handle = ComputeBufferHandle::from_bits(handle_bits)?;
        let mut registry = world.get_resource_mut::<ComputeBufferRegistry>()?;
        registry.ensure_gpu_buffer(handle, gpu, buffers)
    }

    fn dispatch(
        &self,
        ctx: &mut ComputePassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphComputeInvocation<'_>,
    ) {
        let Some(shader_handle) = ComputeShaderHandle::from_bits(invocation.desc.shader()) else {
            tracing::warn!("render graph compute dispatch: invalid compute shader handle");
            return;
        };
        let Some(shaders) = world.get_resource::<ComputeShaderRegistry>() else {
            tracing::warn!("render graph compute dispatch: ComputeShaderRegistry unavailable");
            return;
        };
        let Some(shader_modules) = world.get_resource::<ShaderModuleStore>() else {
            tracing::warn!("render graph compute dispatch: ShaderModuleStore unavailable");
            return;
        };
        let compute_buffers = world.get_resource::<ComputeBufferRegistry>();
        let runtime_textures = world.get_resource::<RuntimeTextureRegistry>();
        let render_textures = world.get_resource::<RenderTextureRegistry>();

        let mut buffer_refs: Vec<(String, &acacia_gpu::api::Buffer)> = Vec::new();
        for (idx, &id) in invocation
            .buffer_writes
            .iter()
            .chain(invocation.buffer_reads.iter())
            .enumerate()
        {
            if let Some(buf) = resources.allocations.buffer(id, resources.buffers) {
                buffer_refs.push((format!("buffer_{idx}"), buf));
            }
        }

        let mut texture_refs: Vec<(String, &acacia_gpu::api::TextureView)> = Vec::new();
        for (name, id) in &invocation.globals.textures {
            if let Some(tex_id) = resources.allocations.texture_handle(*id)
                && let Ok(view) = resources.textures.view(tex_id)
            {
                texture_refs.push((name.clone(), view));
            }
        }
        for (idx, &id) in invocation.texture_reads.iter().enumerate() {
            if let Some(tex_id) = resources.allocations.texture_handle(id)
                && let Ok(view) = resources.textures.view(tex_id)
            {
                texture_refs.push((format!("texture_{idx}"), view));
            }
        }

        let mut storage_texture_refs: Vec<(String, &acacia_gpu::api::TextureView, acacia_rhi::TextureFormat)> =
            Vec::new();
        for (name, id) in invocation.texture_writes {
            if let Some(tex_id) = resources.allocations.texture_handle(*id)
                && let (Ok(view), Ok(format)) = (resources.textures.view(tex_id), resources.textures.format(tex_id))
            {
                storage_texture_refs.push((name.clone(), view, format));
            }
        }

        let vectors: Vec<(String, [f32; 4])> = invocation
            .globals
            .vectors
            .iter()
            .map(|(name, v)| (name.clone(), v.to_array()))
            .collect();
        let matrices: Vec<(String, [[f32; 4]; 4])> = invocation
            .globals
            .matrices
            .iter()
            .map(|(name, m)| (name.clone(), m.to_cols_array_2d()))
            .collect();

        let overrides = GraphComputeOverrides {
            buffers: &buffer_refs,
            textures: &texture_refs,
            storage_textures: &storage_texture_refs,
            floats: &invocation.globals.floats,
            vectors: &vectors,
            matrices: &matrices,
        };

        if let Err(error) = record_compute_dispatch_into_pass(
            ctx.pass(),
            resources.gpu,
            &shader_modules,
            &shaders,
            compute_buffers.as_deref(),
            resources.buffers,
            resources.textures,
            runtime_textures.as_deref(),
            render_textures.as_deref(),
            shader_handle,
            invocation.desc.kernel(),
            [
                invocation.desc.groups_x(),
                invocation.desc.groups_y(),
                invocation.desc.groups_z(),
            ],
            &overrides,
        ) {
            tracing::warn!("render graph compute dispatch failed: {error}");
        }
    }
}

/// Install [`RenderGraphComputeBridge`] backed by `acacia_gpu`'s compute registries.
pub fn install_render_graph_compute_bridge(world: &mut World) {
    world.insert_resource(RenderGraphComputeBridge::new(Arc::new(GpuComputeBridgeBackend)));
}
