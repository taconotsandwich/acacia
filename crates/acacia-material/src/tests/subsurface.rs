use super::*;
use acacia_core::{AssetId, MaterialPipelineKind};
use acacia_gpu::{GpuBindGroupId, GpuBufferId};
use acacia_loader::Handle;
use acacia_render::AcaciaRenderer;
use acacia_render3d::{MaterialId, gpu_mesh::GpuMesh};
use glam::{Mat4, Vec3};

use crate::material::MaterialPassMask;
use crate::{AcaciaGBufferFeature, DiffusionProfile, DrawCommand, MaterialPassBindGroups};
use acacia_core::AlphaMode;

fn graph(world: &World, scatter: bool, samples: u32) -> RhiRenderGraph {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(AcaciaGBufferFeature));
    pipeline.add_feature(Box::new(crate::AcaciaDeferredLightingFeature));
    if scatter {
        pipeline.add_feature(Box::new(AcaciaSubsurfaceFeature::new()));
    }
    let mut graph = RhiRenderGraph::new(32, 32);
    graph.set_sample_count(samples);
    pipeline.build_graph(&mut graph, world);
    graph
}

#[test]
fn mapped_metal_participates_only_in_its_scheduled_output() {
    let mut world = World::new();
    let profile = Handle::new(AssetId::new());
    let mut profiles = DiffusionProfileTable::new();
    profiles.insert(profile.id(), DiffusionProfile::default());
    world.insert_resource(profiles);
    let material_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(
        material_id,
        PbrMaterial {
            metallic: 1.0,
            diffusion_profile: Some(profile),
            ..Default::default()
        },
    );
    world.insert_resource(materials);
    let mut draws = DrawLists::new();
    draws.gbuffer.push(DrawCommand {
        entity_index: 0,
        material_id,
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::GBUFFER,
            GpuBindGroupId::PLACEHOLDER,
        ),
        slot: 0,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Pbr,
        shader: crate::draw::DrawShader::Builtin,
        material_passes: MaterialPassMask::GBUFFER,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        sort_key: crate::sort_key::SortKey::default(),
        crossfade: false,
        double_sided: false,
        instances: None,
        pipeline_override: None,
        lod_fade: 0.0,
    });
    world.insert_resource(draws);
    assert!(
        !graph(&world, true, 1).has_resource("sss_irradiance"),
        "unmapped full metal stays ordinary"
    );
    assert!(profile_usage(&world).packed);
    assert!(!profile_usage(&world).diffuse);
    let map = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&map));
    assert!(acacia_loader::engine::handle_set_loaded(
        &map,
        acacia_image::engine::texture_new(1, 1, acacia_image::ImageFormat::Rgba8, vec![0, 255, 0, 255], Vec::new(),)
    ));
    world
        .resource_mut::<MaterialStore>()
        .get_mut::<PbrMaterial>(material_id)
        .unwrap()
        .metallic_roughness_texture = Some(map);
    let mapped = graph(&world, true, 1);
    assert!(
        mapped.has_resource("sss_irradiance"),
        "metallic map can reduce scalar1 to a scattering dielectric"
    );
    assert_eq!(mapped.scene_color(), "sss_hdr");
    let multisampled = graph(&world, true, 4);
    assert!(multisampled.has_resource("sss_irradiance"));
    assert_eq!(multisampled.scene_color(), "sss_hdr");
    let other = graph(&world, false, 1);
    assert!(!other.has_resource("sss_irradiance"));
    assert_eq!(other.scene_color(), "hdr");
    world
        .resource_mut::<MaterialStore>()
        .get_mut::<PbrMaterial>(material_id)
        .unwrap()
        .subsurface_mask = 0.0;
    assert!(
        !graph(&world, true, 1).has_resource("sss_irradiance"),
        "zero mask does not split"
    );
    assert!(profile_usage(&world).packed);
    assert!(!profile_usage(&world).diffuse);
    world
        .resource_mut::<MaterialStore>()
        .get_mut::<PbrMaterial>(material_id)
        .unwrap()
        .subsurface_mask = 1.0;
    {
        let mut material_store = world.resource_mut::<MaterialStore>();
        let material = material_store.get_mut::<PbrMaterial>(material_id).unwrap();
        material.shading_model = crate::ShadingModel::Eye;
        material.metallic = 0.0;
        material.metallic_roughness_texture = None;
    }
    assert!(
        !graph(&world, true, 4).has_resource("sss_irradiance"),
        "Eye without an iris map is entirely iris and must not schedule diffusion"
    );
    assert!(profile_usage(&world).packed);
    assert!(!profile_usage(&world).diffuse);
    world.resource_mut::<DrawLists>().gbuffer.clear();
    assert!(!profile_usage(&world).packed);
    assert!(
        !graph(&world, true, 1).has_resource("sss_irradiance"),
        "another output without the draw stays ordinary"
    );
}

#[test]
fn gpu_culled_view_excludes_subsurface_draws_outside_layer_mask_or_frustum() {
    use acacia_render3d::{InstanceData, InstanceTable};
    use bytemuck::Zeroable;

    let mut world = World::new();
    let profile = Handle::new(AssetId::new());
    let mut profiles = DiffusionProfileTable::new();
    profiles.insert(profile.id(), DiffusionProfile::default());
    world.insert_resource(profiles);
    let material_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(
        material_id,
        PbrMaterial {
            metallic: 0.0,
            subsurface_mask: 1.0,
            diffusion_profile: Some(profile),
            ..Default::default()
        },
    );
    world.insert_resource(materials);

    let mut table = InstanceTable::new();
    let range = table.allocate_range(1);
    table.write_range(
        range.first,
        &[InstanceData {
            model_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            previous_model_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            bounds_center: [0.0, 0.0, -5.0],
            bounds_radius: 1.0,
            layer_mask: 0b01,
            ..InstanceData::zeroed()
        }],
    );
    world.insert_resource(table);

    let mut draws = DrawLists::new();
    draws.gbuffer.push(DrawCommand {
        entity_index: 0,
        material_id,
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::new(0.0, 0.0, -5.0),
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::GBUFFER,
            GpuBindGroupId::PLACEHOLDER,
        ),
        slot: range.first,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Pbr,
        shader: crate::draw::DrawShader::Builtin,
        material_passes: MaterialPassMask::GBUFFER,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        sort_key: crate::sort_key::SortKey::default(),
        crossfade: false,
        double_sided: false,
        instances: None,
        pipeline_override: None,
        lod_fade: 0.0,
    });
    world.insert_resource(draws);

    let open_planes = [[0.0, 0.0, -1.0, 100.0]; 6];
    let cull_planes = [[0.0, 0.0, 1.0, 0.0]; 6];

    world.insert_resource(crate::opaque_batches::builder::build_gpu_culled_batch_plan(
        Vec::new(),
        open_planes,
        0b10,
        true,
        256,
    ));
    let other_layer = profile_usage(&world);
    assert!(!other_layer.packed && !other_layer.diffuse);
    assert_eq!(graph(&world, true, 1).scene_color(), "hdr");

    world.insert_resource(crate::opaque_batches::builder::build_gpu_culled_batch_plan(
        Vec::new(),
        cull_planes,
        0b01,
        true,
        256,
    ));
    let outside_frustum = profile_usage(&world);
    assert!(!outside_frustum.packed && !outside_frustum.diffuse);
    assert_eq!(graph(&world, true, 1).scene_color(), "hdr");

    world.insert_resource(crate::opaque_batches::builder::build_gpu_culled_batch_plan(
        Vec::new(),
        open_planes,
        0b01,
        true,
        256,
    ));
    let visible = profile_usage(&world);
    assert!(visible.packed && visible.diffuse);
    assert_eq!(graph(&world, true, 1).scene_color(), "sss_hdr");
}
