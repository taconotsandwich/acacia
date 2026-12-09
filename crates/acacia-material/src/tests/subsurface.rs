use super::*;
use acacia_core::{AssetId, MaterialPipelineKind};
use acacia_gpu::{GpuBindGroupId, GpuBufferId};
use acacia_loader::Handle;
use acacia_render::RenderPipeline;
use acacia_render3d::{MaterialId, gpu_mesh::GpuMesh};
use glam::{Mat4, Vec3};

use crate::material::MaterialPassMask;
use crate::{AlphaMode, DiffusionProfile, DrawCommand, GBufferFeature, MaterialPassBindGroups};

fn graph(world: &World, scatter: bool, samples: u32) -> RenderGraph {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(GBufferFeature));
    pipeline.add_feature(Box::new(crate::DeferredLightingFeature));
    if scatter {
        pipeline.add_feature(Box::new(SubsurfaceFeature::new()));
    }
    let mut graph = RenderGraph::new(32, 32);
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
        model_bind_group: GpuBindGroupId::PLACEHOLDER,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Pbr,
        material_passes: MaterialPassMask::GBUFFER,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: crate::sort_key::SortKey::default(),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
        instance_row: 0,
    });
    world.insert_resource(draws);
    assert!(
        !graph(&world, true, 1).has_resource("sss_irradiance"),
        "unmapped full metal stays ordinary"
    );
    assert!(profile_usage(&world).packed);
    assert!(!profile_usage(&world).diffuse);
    let map = Handle::new(AssetId::new());
    assert!(map.set_loading());
    assert!(map.set_loaded(acacia_image::Texture {
        width: 1,
        height: 1,
        format: acacia_image::ImageFormat::Rgba8,
        data: vec![0, 255, 0, 255],
        mips: Vec::new(),
    }));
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
        let material = world
            .resource_mut::<MaterialStore>()
            .get_mut::<PbrMaterial>(material_id)
            .unwrap();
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
