use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};

use acacia_post::{AcaciaCompositeFeature, AcaciaTonemapFeature};

#[test]
fn gbuffer_feature_produces_slots() {
    let feature = AcaciaGBufferFeature;
    let produces = feature.produces();
    assert!(produces.contains(&PipelineSlot::Color("albedo".into())));
    assert!(produces.contains(&PipelineSlot::Color("normal".into())));
    assert!(produces.contains(&PipelineSlot::Color("metallic_roughness".into())));
    assert!(produces.contains(&PipelineSlot::Color("emissive".into())));
    assert!(produces.contains(&PipelineSlot::Color("model".into())));
    assert!(produces.contains(&PipelineSlot::Depth("depth".into())));
    assert!(!produces.contains(&PipelineSlot::Buffer("light_buffer".into())));
}

#[test]
fn deferred_lighting_requires_gbuffer() {
    let feature = AcaciaDeferredLightingFeature;
    let requires = feature.requires();
    assert!(requires.contains(&PipelineSlot::Color("albedo".into())));
    assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
    assert!(requires.contains(&PipelineSlot::Color("emissive".into())));
    assert!(requires.contains(&PipelineSlot::Color("model".into())));
    assert!(requires.contains(&PipelineSlot::Depth("depth".into())));
    assert!(requires.contains(&PipelineSlot::Buffer("light_buffer".into())));
}

#[test]
fn deferred_lighting_produces_hdr() {
    let feature = AcaciaDeferredLightingFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
}

#[test]
fn pipeline_validates_with_pbr_features() {
    let mut pipeline = acacia_render::AcaciaRenderer::new();
    pipeline.add_feature(Box::new(AcaciaGBufferFeature));
    pipeline.add_feature(Box::new(AcaciaDeferredLightingFeature));
    pipeline.add_feature(Box::new(AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));
    assert!(pipeline.validate().is_ok());
}

fn gbuffer_command() -> DrawCommand {
    use acacia_gpu::{GpuBindGroupId, GpuBufferId};
    DrawCommand {
        entity_index: 0,
        material_id: acacia_render3d::MaterialId(acacia_core::AssetId::NIL),
        gpu_mesh: acacia_render3d::gpu_mesh::GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: glam::Mat4::IDENTITY,
        bounds_center: glam::Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: crate::MaterialPassBindGroups::for_passes(
            MaterialPassMask::GBUFFER,
            GpuBindGroupId::PLACEHOLDER,
        ),
        slot: 0,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: acacia_core::AlphaMode::Opaque,
        pipeline_kind: acacia_core::MaterialPipelineKind::Pbr,
        shader: crate::draw::DrawShader::Builtin,
        material_passes: MaterialPassMask::GBUFFER,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        sort_key: crate::sort_key::SortKey::default(),
        crossfade: false,
        double_sided: false,
        instances: None,
        pipeline_override: None,
        lod_fade: 0.0,
    }
}

#[test]
fn draw_pbr_reports_whether_every_draw_was_encoded() {
    use acacia_gpu::{BindGroupStore, BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool, TextureStore};
    use std::sync::{Arc, Mutex};
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let layout = acacia_render3d::create_instance_table_layout(&gpu, &mut bind_groups);
    let mut table = InstanceTable::new();
    table
        .initialize_gpu(&gpu, &mut buffers, &mut bind_groups, layout)
        .unwrap();
    let mut world = World::new();
    world.insert_resource(table);
    let output = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT,
        ),
    );
    let encoded = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&encoded);
    let command = gbuffer_command();
    let mut graph = RhiRenderGraph::new(4, 4);
    graph.import_texture("output", output);
    graph.add_pass("pbr", |b| {
        b.write_to("output");
        b.set_execute_with_world(move |ctx, world, res| {
            let pass = ctx.pass();
            let nothing = draw_pbr(
                pass,
                world,
                res,
                std::iter::empty(),
                &mut LightingGroups::default(),
                |_| unreachable!("no draw picks a pipeline"),
            );
            let draws = std::iter::once((&command, MaterialPassMask::GBUFFER));
            let not_ready = draw_pbr(pass, world, res, draws, &mut LightingGroups::default(), |_| {
                Err(acacia_gpu::GpuError::PipelineNotReady)
            });
            recorded.lock().unwrap().extend([nothing, not_ready]);
        });
    });
    graph.set_output("output");
    graph
        .execute_with_world(
            &gpu,
            &mut TexturePool::new(),
            &mut BufferPool::new(),
            &mut textures,
            &mut buffers,
            &PipelineCache::new(),
            &bind_groups,
            &SamplerCache::new(),
            &world,
        )
        .expect("graph executes");
    assert_eq!(*encoded.lock().unwrap(), [true, false]);
}

#[test]
fn deferred_frame_graph_pass_order() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&AcaciaGBufferFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDeferredLightingFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(names, vec!["gbuffer", "deferred_lighting", "tonemap", "composite"]);
}

#[test]
fn deferred_receiver_instances_uses_instance_table_or_placeholder() {
    use acacia_gpu::{BindGroupStore, BufferStore};
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let placeholder_record: [acacia_render3d::InstanceData; 1] = [bytemuck::Zeroable::zeroed()];
    let placeholder = gpu
        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("test_deferred_placeholder_instances"),
            contents: bytemuck::bytes_of(&placeholder_record),
            usage: acacia_rhi::BufferUsages::STORAGE,
        })
        .unwrap();

    let mut world = World::new();
    let missing = deferred::receiver_instances(&world, &buffers, &placeholder);
    assert!(std::ptr::eq(missing, &placeholder));

    let layout = acacia_render3d::create_instance_table_layout(&gpu, &mut bind_groups);
    let mut table = InstanceTable::new();
    table
        .initialize_gpu(&gpu, &mut buffers, &mut bind_groups, layout)
        .unwrap();
    let table_buffer_id = table.buffer().unwrap();
    world.insert_resource(table);

    let bound = deferred::receiver_instances(&world, &buffers, &placeholder);
    let expected = buffers.get(table_buffer_id).unwrap();
    assert!(std::ptr::eq(bound, expected));
}
