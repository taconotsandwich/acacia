#[cfg(feature = "acacia-animation3d")]
use acacia_core::engine::EntityBits;
#[cfg(feature = "acacia-animation3d")]
use std::sync::Arc;

#[cfg(feature = "acacia-animation3d")]
use acacia_core::Entity;
use acacia_ecs::World;
#[cfg(feature = "acacia-animation3d")]
use acacia_gpu::FrameUploadBatch;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuBufferId, GpuDevice, PipelineCache, SamplerCache, TexturePool,
    TextureStore,
};
#[cfg(feature = "acacia-animation3d")]
use acacia_mesh::{Mesh, SURFACE_VERTEX_STRIDE, SurfaceVertex};
use acacia_render::engine::RhiRenderGraph;
use acacia_render3d::{
    AcaciaSkinnedMeshDeformFeature, SKINNED_DEFORMATION_READY, SkinnedMeshDeformerGpu, SkinnedMeshGpuStore,
};
#[cfg(feature = "acacia-animation3d")]
use acacia_render3d::{MorphTargetSet, MorphWeight, SkinnedMeshRenderer};
#[cfg(feature = "acacia-animation3d")]
use acacia_rhi::BufferUsages;

/// A deformation store with both kernels compiled for `gpu`'s backend.
pub(crate) fn deformer_store(gpu: &GpuDevice) -> SkinnedMeshGpuStore {
    let registry = acacia_shader_groups::ShaderRegistry {
        registries: vec![("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS)],
        groups: Vec::new(),
    };
    let library =
        acacia_shader_test_support::shared_library(&registry, acacia_shader_test_support::shader_backend(gpu));
    let mut store = SkinnedMeshGpuStore::new();
    store.install_deformer(SkinnedMeshDeformerGpu::from_library(gpu, &library).unwrap());
    store
}

/// Runs the dispatches the store in `world` queued, as a frame's render
/// graph does.
pub(crate) fn run_deformation(gpu: &GpuDevice, world: &World, buffers: &mut BufferStore) {
    let mut graph = RhiRenderGraph::new(1, 1);
    acacia_render::engine::run_feature_passes(&AcaciaSkinnedMeshDeformFeature, &mut graph, world);
    graph.set_output(SKINNED_DEFORMATION_READY);
    graph
        .execute_with_world(
            gpu,
            &mut TexturePool::new(),
            &mut BufferPool::new(),
            &mut TextureStore::new(),
            buffers,
            &PipelineCache::new(),
            &BindGroupStore::new(),
            &SamplerCache::new(),
            world,
        )
        .unwrap();
}

/// Every byte of `handle`.
pub(crate) fn read_buffer_bytes(gpu: &GpuDevice, buffers: &BufferStore, handle: GpuBufferId) -> Vec<u8> {
    let buffer = buffers.get(handle).unwrap();
    pollster::block_on(gpu.read_buffer(buffer, 0..buffer.size(), None)).unwrap()
}

/// The first `vertex_count` vertices of `handle`.
#[cfg(feature = "acacia-animation3d")]
pub(crate) fn read_vertices(
    gpu: &GpuDevice,
    buffers: &BufferStore,
    handle: GpuBufferId,
    vertex_count: usize,
) -> Vec<SurfaceVertex> {
    let size = vertex_count as u64 * SURFACE_VERTEX_STRIDE;
    let bytes = pollster::block_on(gpu.read_buffer(buffers.get(handle).unwrap(), 0..size, None)).unwrap();
    bytemuck::pod_collect_to_vec(&bytes)
}

pub(crate) fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

/// `mesh`'s canonical vertices in a storage buffer, as deformation reads them.
#[cfg(feature = "acacia-animation3d")]
pub(crate) fn base_vertices(gpu: &GpuDevice, buffers: &mut BufferStore, mesh: &Mesh) -> GpuBufferId {
    let source = acacia_mesh::engine::surface_vertices(mesh);
    buffers.create_init(
        gpu,
        "mesh_deform_base",
        bytemuck::cast_slice(&source),
        BufferUsages::STORAGE,
    )
}

/// One frame of `entity`'s deformation by `renderer`: the store's frame
/// begun, the entity prepared and the frame's uploads submitted. `mesh` is
/// `base_mesh`, or with `source_vertices` a LOD level of it.
#[cfg(feature = "acacia-animation3d")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn skinned_frame(
    gpu: &GpuDevice,
    world: &mut World,
    buffers: &mut BufferStore,
    entity: Entity,
    base_mesh: &Mesh,
    mesh: &Arc<Mesh>,
    source_vertices: Option<&[u32]>,
    renderer: &SkinnedMeshRenderer,
    base: GpuBufferId,
) -> Option<GpuBufferId> {
    let mut uploads = FrameUploadBatch::new();
    let output = {
        let mut store = world.resource_mut::<SkinnedMeshGpuStore>();
        store.begin_frame();
        store.prepare(
            entity,
            base_mesh,
            Arc::clone(mesh),
            source_vertices,
            renderer,
            base,
            gpu,
            buffers,
            &mut uploads,
        )
    };
    uploads.submit(gpu).unwrap();
    output
}

/// `renderer`'s deformation of `mesh` after one dispatch, from the mesh's
/// canonical vertices.
#[cfg(feature = "acacia-animation3d")]
pub(crate) fn deform_renderer(gpu: &GpuDevice, mesh: Mesh, renderer: &SkinnedMeshRenderer) -> Vec<SurfaceVertex> {
    let mut buffers = BufferStore::new();
    let base = base_vertices(gpu, &mut buffers, &mesh);
    let mut world = World::new();
    world.insert_resource(deformer_store(gpu));
    let mesh = Arc::new(mesh);
    let output = skinned_frame(
        gpu,
        &mut world,
        &mut buffers,
        Entity::new(1, 1),
        &mesh,
        &mesh,
        None,
        renderer,
        base,
    )
    .expect("the deformation inputs are valid");
    run_deformation(gpu, &world, &mut buffers);
    read_vertices(gpu, &buffers, output, mesh.vertex_count())
}

/// One frame of `entity`'s static morph: the output it publishes, with the
/// frame's uploads submitted.
#[cfg(feature = "acacia-animation3d")]
pub(crate) fn static_morph_frame(
    gpu: &GpuDevice,
    world: &mut World,
    buffers: &mut BufferStore,
    entity: Entity,
    mesh: &Arc<Mesh>,
    targets: &Arc<MorphTargetSet>,
    weights: &[MorphWeight],
) -> Option<GpuBufferId> {
    let mut uploads = FrameUploadBatch::new();
    let output = world.resource_mut::<SkinnedMeshGpuStore>().prepare_static_morph(
        entity,
        Arc::clone(mesh),
        targets,
        weights,
        gpu,
        buffers,
        &mut uploads,
    );
    uploads.submit(gpu).unwrap();
    output
}

/// `mesh` statically morphed by `weights`, read back after one frame.
#[cfg(feature = "acacia-animation3d")]
pub(crate) fn static_morph_vertices(
    gpu: &GpuDevice,
    mesh: &Arc<Mesh>,
    targets: &Arc<MorphTargetSet>,
    weights: &[MorphWeight],
) -> Vec<SurfaceVertex> {
    let mut buffers = BufferStore::new();
    let mut world = World::new();
    world.insert_resource(deformer_store(gpu));
    let entity = Entity::new(1, 1);
    let output = static_morph_frame(gpu, &mut world, &mut buffers, entity, mesh, targets, weights)
        .expect("the static morph inputs are valid");
    run_deformation(gpu, &world, &mut buffers);
    read_vertices(gpu, &buffers, output, mesh.vertex_count())
}
