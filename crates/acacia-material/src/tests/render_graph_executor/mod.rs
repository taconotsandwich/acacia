use acacia_core::engine::EntityBits;
use std::sync::Arc;

use acacia_app::RenderLayerMask;
use acacia_core::{AlphaMode, AssetId, AssetRef, Entity, MaterialPipelineKind, Matrix4x4, Vector4};
use acacia_ecs::World;
use acacia_gpu::{GpuBindGroupId, GpuBufferId};
use acacia_mesh::MeshVertexAttributes;
use acacia_render::engine::{
    PassGlobals, RenderGraphMaterialExecutor, RhiRenderGraph, culling_results_from_visible,
    render_graph_context_for_output, unwrap_rhi_graph, wrap_rhi_graph,
};
use acacia_render::material::{MaterialPassTag, MaterialProperty, MaterialPropertyKind};
use acacia_render::{AcaciaRenderFeature, CullingParams, RenderSortCriteria, RenderStateBlock, RendererListDesc};
use acacia_render3d::{GpuMesh, InstanceTable, MaterialId};
use acacia_value::Value;
use glam::{Mat4, Vec3, Vec4};

use super::{
    GeometryCandidate, MaterialRenderGraphExecutor, collect_override_candidates, draw_mesh_instance_records,
    is_default_opaque_list, matches_culling_mask, patch_authored_uniforms, sort_geometry_candidates,
};
use crate::draw::{AuthoredDrawCommand, DrawCommand, DrawLists, MaterialPassBindGroups};
use crate::features::AcaciaOpaqueFeature;
use crate::material::MaterialPassMask;
use crate::sort_key::SortKey;

#[test]
fn opaque_feature_adds_unlit_forward_via_public_render_graph_verbs() {
    let mut world = World::new();
    world.insert_resource(RenderGraphMaterialExecutor::new(Arc::new(
        MaterialRenderGraphExecutor::new(),
    )));

    let rhi = RhiRenderGraph::new(128, 128);
    let ctx = render_graph_context_for_output(&rhi, &world);
    let mut graph = wrap_rhi_graph(rhi, Some(&world));
    AcaciaOpaqueFeature.add_passes(&mut graph, &ctx);
    let mut rhi = unwrap_rhi_graph(graph);

    assert_eq!(acacia_render::debug::pass_names(&rhi), ["unlit_forward"]);
    assert!(rhi.has_resource("hdr"));
    assert!(rhi.has_resource("depth"));
    rhi.set_output("hdr");
    let compiled = rhi.compile().expect("opaque graph compiles cleanly");
    assert_eq!(
        acacia_render::debug::compiled_pass_names(&rhi, &compiled),
        ["unlit_forward"]
    );
}

#[test]
fn opaque_feature_reads_existing_depth_when_gbuffer_already_wrote_it() {
    let mut world = World::new();
    world.insert_resource(RenderGraphMaterialExecutor::new(Arc::new(
        MaterialRenderGraphExecutor::new(),
    )));

    let mut rhi = RhiRenderGraph::new(64, 64);
    rhi.add_pass("pre_gbuffer", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    let ctx = render_graph_context_for_output(&rhi, &world);
    let mut graph = wrap_rhi_graph(rhi, Some(&world));
    AcaciaOpaqueFeature.add_passes(&mut graph, &ctx);
    let mut rhi = unwrap_rhi_graph(graph);

    assert_eq!(acacia_render::debug::pass_names(&rhi), ["pre_gbuffer", "unlit_forward"]);
    rhi.set_output("hdr");
    let compiled = rhi
        .compile()
        .expect("deferred + opaque graph compiles without depth cycle");
    assert_eq!(
        acacia_render::debug::compiled_pass_names(&rhi, &compiled),
        ["pre_gbuffer", "unlit_forward"]
    );
}

#[test]
fn default_opaque_predicate_distinguishes_fast_and_custom_renderer_lists() {
    assert!(is_default_opaque_list(&RendererListDesc::new(MaterialPassTag::OPAQUE)));
    assert!(!is_default_opaque_list(&RendererListDesc::new(
        MaterialPassTag::TRANSPARENT
    )));
    assert!(!is_default_opaque_list(&RendererListDesc::new(MaterialPassTag::new(
        "outline"
    ))));
    assert!(!is_default_opaque_list(
        &RendererListDesc::new(MaterialPassTag::OPAQUE).with_sort_criteria(RenderSortCriteria::BackToFront)
    ));
    assert!(!is_default_opaque_list(
        &RendererListDesc::new(MaterialPassTag::OPAQUE).with_culling_mask(RenderLayerMask::new(0b11))
    ));
    assert!(!is_default_opaque_list(
        &RendererListDesc::new(MaterialPassTag::OPAQUE).with_override_material(AssetRef::new(AssetId::new()))
    ));
    assert!(!is_default_opaque_list(
        &RendererListDesc::new(MaterialPassTag::OPAQUE)
            .with_override_state(RenderStateBlock::new().with_depth_write(false))
    ));
    assert!(!is_default_opaque_list(
        &RendererListDesc::new(MaterialPassTag::OPAQUE).with_view_matrix(Matrix4x4::IDENTITY)
    ));
    let empty_results = culling_results_from_visible(
        Vec::new(),
        &CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY),
    );
    assert!(!is_default_opaque_list(
        &RendererListDesc::new(MaterialPassTag::OPAQUE).with_culling_results(empty_results)
    ));
}

#[test]
fn patch_authored_uniforms_applies_pass_globals_and_blit_tint() {
    let properties = vec![
        MaterialProperty::uniform("strength", MaterialPropertyKind::Float, 0, Value::from_f32(1.0)),
        MaterialProperty::uniform("offset", MaterialPropertyKind::Vec2, 4, Value::from_f32(0.0)),
        MaterialProperty::uniform("tint", MaterialPropertyKind::Color, 16, Value::from_f32(1.0)),
    ];
    let mut words = vec![0u32; 8];
    let mut globals = PassGlobals::default();
    globals.set_float("strength".to_owned(), 2.5);
    globals.set_vector("offset".to_owned(), Vec4::new(0.25, 0.75, 0.0, 0.0));

    patch_authored_uniforms(
        &properties,
        &mut words,
        &globals,
        Some(Vector4::new(0.5, 0.25, 0.125, 1.0)),
    );

    assert_eq!(f32::from_bits(words[0]), 2.5);
    assert_eq!(f32::from_bits(words[1]), 0.25);
    assert_eq!(f32::from_bits(words[2]), 0.75);
    assert_eq!(f32::from_bits(words[4]), 0.5);
    assert_eq!(f32::from_bits(words[5]), 0.25);
    assert_eq!(f32::from_bits(words[6]), 0.125);
    assert_eq!(f32::from_bits(words[7]), 1.0);
}

#[test]
fn custom_pass_tag_draws_route_to_authored_custom_and_respect_culling_and_sorting() {
    let mut table = InstanceTable::new();
    let range = table.allocate_range(2);
    table.set_layer_mask(
        acacia_render3d::InstanceRange {
            first: range.first,
            count: 1,
        },
        0b01,
    );
    table.set_layer_mask(
        acacia_render3d::InstanceRange {
            first: range.first + 1,
            count: 1,
        },
        0b10,
    );
    assert!(matches_culling_mask(Some(&table), range.first, Some(0b01)));
    assert!(!matches_culling_mask(Some(&table), range.first, Some(0b10)));
    assert!(matches_culling_mask(Some(&table), range.first + 1, Some(0b10)));

    let outline = MaterialPassTag::new("outline");
    let mesh = GpuMesh {
        vertex_buffer: GpuBufferId::PLACEHOLDER,
        index_buffer: GpuBufferId::PLACEHOLDER,
        vertex_count: 3,
        index_count: 3,
        vertex_format: MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    };
    let mut lists = DrawLists::new();
    lists.push_authored(AuthoredDrawCommand {
        entity: Entity::new(1, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: mesh.clone(),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::new(0.0, 0.0, -10.0),
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: range.first,
        pipelines: Arc::from([]),
        tag: outline.clone(),
        sort_key: SortKey::encode(0, 1, 0, 1),
        crossfade: false,
        instances: None,
    });
    lists.unlit.push(DrawCommand {
        entity_index: 2,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: mesh,
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::new(0.0, 0.0, -2.0),
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        slot: range.first + 1,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        shader: crate::draw::DrawShader::Builtin,
        material_passes: MaterialPassMask::FORWARD,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        sort_key: SortKey::encode(0, 2, 0, 2),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
    });

    assert_eq!(lists.authored_custom.len(), 1);
    let mut custom_out: Vec<GeometryCandidate> = Vec::new();
    collect_override_candidates(&lists, &outline, Some(&table), Some(0b01), None, &mut custom_out);
    assert_eq!(custom_out.len(), 1);

    let mut filtered_out: Vec<GeometryCandidate> = Vec::new();
    collect_override_candidates(&lists, &outline, Some(&table), Some(0b10), None, &mut filtered_out);
    assert!(filtered_out.is_empty());

    let only_entity_1 = culling_results_from_visible(
        vec![Entity::new(1, 1)],
        &CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY).with_culling_mask(RenderLayerMask::new(0b01)),
    );
    let only_entity_2 = culling_results_from_visible(
        vec![Entity::new(2, 1)],
        &CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY).with_culling_mask(RenderLayerMask::new(0b11)),
    );
    let mut culled_in: Vec<GeometryCandidate> = Vec::new();
    collect_override_candidates(
        &lists,
        &outline,
        Some(&table),
        None,
        Some(&only_entity_1),
        &mut culled_in,
    );
    assert_eq!(culled_in.len(), 1);

    let mut culled_out: Vec<GeometryCandidate> = Vec::new();
    collect_override_candidates(
        &lists,
        &outline,
        Some(&table),
        None,
        Some(&only_entity_2),
        &mut culled_out,
    );
    assert!(culled_out.is_empty());

    let mut opaque_culled_in: Vec<GeometryCandidate> = Vec::new();
    collect_override_candidates(
        &lists,
        &MaterialPassTag::OPAQUE,
        Some(&table),
        None,
        Some(&only_entity_2),
        &mut opaque_culled_in,
    );
    assert_eq!(opaque_culled_in.len(), 1);

    let mut opaque_culled_out: Vec<GeometryCandidate> = Vec::new();
    collect_override_candidates(
        &lists,
        &MaterialPassTag::OPAQUE,
        Some(&table),
        None,
        Some(&only_entity_1),
        &mut opaque_culled_out,
    );
    assert!(opaque_culled_out.is_empty());

    let mut sorted = vec![
        GeometryCandidate {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            index_count: 3,
            instance_range: 0..1,
            sort_key: 2,
            bounds_center: Vec3::new(0.0, 0.0, -10.0),
        },
        GeometryCandidate {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            index_count: 3,
            instance_range: 1..2,
            sort_key: 1,
            bounds_center: Vec3::new(0.0, 0.0, -2.0),
        },
    ];
    sort_geometry_candidates(&mut sorted, RenderSortCriteria::FrontToBack, Vec3::ZERO);
    assert_eq!(sorted[0].instance_range, 1..2);
    sort_geometry_candidates(&mut sorted, RenderSortCriteria::BackToFront, Vec3::ZERO);
    assert_eq!(sorted[0].instance_range, 0..1);
}

#[test]
fn draw_mesh_instance_counts_past_the_device_storage_binding_are_rejected() {
    use acacia_render::RenderGraphError;
    use acacia_render3d::InstanceData;
    use acacia_rhi::GraphicsLimits;

    let limits = GraphicsLimits::default();
    let bindable = u32::try_from(limits.max_storage_buffer_binding_size / size_of::<InstanceData>() as u64).unwrap();
    assert_eq!(draw_mesh_instance_records(&limits, 1), Ok(1));
    assert_eq!(draw_mesh_instance_records(&limits, 64), Ok(64));
    assert_eq!(draw_mesh_instance_records(&limits, bindable), Ok(bindable as usize));
    assert_eq!(
        draw_mesh_instance_records(&limits, bindable + 1),
        Err(RenderGraphError::InvalidInstanceCount { count: bindable + 1 })
    );
    assert_eq!(
        draw_mesh_instance_records(&limits, u32::MAX),
        Err(RenderGraphError::InvalidInstanceCount { count: u32::MAX })
    );

    let wide = GraphicsLimits {
        max_storage_buffer_binding_size: u64::MAX,
        ..GraphicsLimits::default()
    };
    assert_eq!(draw_mesh_instance_records(&wide, u32::MAX), Ok(u32::MAX as usize));
}
