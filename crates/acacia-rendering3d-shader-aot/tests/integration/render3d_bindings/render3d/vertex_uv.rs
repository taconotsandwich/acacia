use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, FrameUploadBatch, GpuDevice, PipelineCache, SamplerCache, TexturePool,
    TextureStore,
};
use acacia_render::engine::RhiRenderGraph;
use acacia_render3d::{
    AcaciaSkinnedMeshDeformFeature, SKINNED_DEFORMATION_READY, SkinnedMeshDeformerGpu, SkinnedMeshGpuStore,
    SkinnedMeshRenderer,
};
use acacia_rhi::BufferUsages;
use acacia_shader_groups::ShaderRegistry;

pub(crate) fn qualify(gpu: &GpuDevice) {
    let registry = ShaderRegistry {
        registries: vec![("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS)],
        groups: Vec::new(),
    };
    let library =
        acacia_shader_test_support::shared_library(&registry, acacia_shader_test_support::shader_backend(gpu));
    let mut mesh = acacia_mesh::cube_mesh();
    let count = mesh.vertex_count();
    let base_uvs = acacia_mesh::engine::uvs(&mesh).to_vec();
    acacia_mesh::engine::set_uv_sets(
        &mut mesh,
        vec![
            base_uvs,
            (0..count).map(|index| [index as f32 / count as f32, 0.75]).collect(),
        ],
    );
    let source = acacia_mesh::engine::surface_vertices(&mesh);
    let mut buffers = BufferStore::new();
    let base = buffers.create_init(
        gpu,
        "uv_skin_source",
        bytemuck::cast_slice(&source),
        BufferUsages::STORAGE,
    );
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(
        vec![glam::Mat4::from_translation(glam::Vec3::new(2.0, 0.0, 0.0)).to_script()],
        acacia_core::SkinInfluences::new(
            vec![1; count],
            vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }; count],
        )
        .unwrap(),
    );
    let mut store = SkinnedMeshGpuStore::new();
    store.install_deformer(SkinnedMeshDeformerGpu::from_library(gpu, &library).unwrap());
    let mut uploads = FrameUploadBatch::new();
    let mesh = Arc::new(mesh);
    let output = store
        .prepare(
            acacia_core::Entity::new(7, 1),
            &mesh,
            Arc::clone(&mesh),
            None,
            &renderer,
            base,
            gpu,
            &mut buffers,
            &mut uploads,
        )
        .unwrap();
    uploads.submit(gpu).unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(store);
    let mut graph = RhiRenderGraph::new(1, 1);
    acacia_render::engine::run_feature_passes(&AcaciaSkinnedMeshDeformFeature, &mut graph, &world);
    graph.set_output(SKINNED_DEFORMATION_READY);
    graph
        .execute_with_world(
            gpu,
            &mut TexturePool::new(),
            &mut BufferPool::new(),
            &mut TextureStore::new(),
            &mut buffers,
            &PipelineCache::new(),
            &BindGroupStore::new(),
            &SamplerCache::new(),
            &world,
        )
        .unwrap();
    let bytes = pollster::block_on(gpu.read_buffer(
        buffers.get(output).unwrap(),
        0..(source.len() * std::mem::size_of::<acacia_mesh::SurfaceVertex>()) as u64,
        None,
    ))
    .unwrap();
    let deformed = bytemuck::cast_slice::<u8, acacia_mesh::SurfaceVertex>(&bytes);
    assert_eq!(deformed.len(), source.len());
    for (index, (actual, source)) in deformed.iter().zip(&source).enumerate() {
        assert_eq!(
            actual.position,
            [source.position[0] + 2.0, source.position[1], source.position[2]],
            "vertex {index} deforms with the canonical stride"
        );
        assert_eq!(actual.uv, source.uv, "material UV remains intact at vertex {index}");
        assert_eq!(
            actual.lightmap_uv, source.lightmap_uv,
            "lightmap UV remains intact at vertex {index}"
        );
    }
}
