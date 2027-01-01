use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_gpu::engine::compute_kernel_from_parts;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuBufferId, GpuDevice, PipelineCache, SamplerCache, TexturePool,
    TextureStore,
};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureUsages};

use super::ShaderBits;
use crate::engine::{
    ComputePassContext, RenderGraphComputeBackend, RenderGraphComputeBridge, RenderGraphComputeInvocation,
    RenderResources, RhiRenderGraph, unwrap_rhi_graph, wrap_rhi_graph,
};
use crate::render_graph::{ComputeDispatchDesc, GraphTextureDesc};

/// Records the names of the texture writes of each dispatch it runs.
struct WriteNames(Arc<Mutex<Vec<Vec<String>>>>);

impl RenderGraphComputeBackend for WriteNames {
    fn ensure_gpu_buffer(&self, _: &mut World, _: u64, _: &GpuDevice, _: &mut BufferStore) -> Option<GpuBufferId> {
        None
    }

    fn dispatch(
        &self,
        _: &mut ComputePassContext<'_>,
        _: &World,
        _: &RenderResources<'_>,
        invocation: &RenderGraphComputeInvocation<'_>,
    ) {
        let names = invocation.texture_writes.iter().map(|(name, _)| name.clone()).collect();
        self.0.lock().unwrap().push(names);
    }
}

#[test]
fn compute_dispatches_name_each_texture_write_after_its_graph_texture() {
    let fixture = crate::timestamp_test_support::Fixture::with_resources();
    let gpu = fixture.gpu.clone();
    let mut textures = TextureStore::new();
    let target = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba16Float,
            TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
        ),
    );
    let mut rhi = RhiRenderGraph::new(8, 8);
    rhi.import_texture("target", target);
    rhi.set_output("target");
    let mut graph = wrap_rhi_graph(rhi, None);
    let output = graph.frame_output().unwrap();
    let scratch = graph
        .create_texture(GraphTextureDesc::new("scratch", acacia_gpu::TextureFormat::Rgba16Float))
        .unwrap();
    let kernel = compute_kernel_from_parts(7, 0);
    graph
        .add_compute_pass("named_writes", |pass| {
            pass.write_texture(scratch)?;
            pass.write_texture(output)?;
            pass.dispatch(ComputeDispatchDesc::new(&ShaderBits(7), kernel, 1, 1, 1))?;
            pass.dispatch(ComputeDispatchDesc::new(&ShaderBits(7), kernel, 2, 1, 1))
        })
        .unwrap();

    let names = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    world.insert_resource(RenderGraphComputeBridge::new(Arc::new(WriteNames(names.clone()))));
    unwrap_rhi_graph(graph)
        .execute_with_world(
            &gpu,
            &mut TexturePool::new(),
            &mut BufferPool::new(),
            &mut textures,
            &mut BufferStore::new(),
            &PipelineCache::new(),
            &BindGroupStore::new(),
            &SamplerCache::new(),
            &world,
        )
        .unwrap();

    let written = ["scratch".to_string(), "target".to_string()];
    assert_eq!(*names.lock().unwrap(), [written.clone(), written]);
}
