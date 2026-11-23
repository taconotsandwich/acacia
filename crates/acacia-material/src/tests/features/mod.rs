use super::*;
use acacia_core::AlphaMode;
use acacia_core::MaterialPipelineKind;
use acacia_gpu::GpuTextureId;
use acacia_post::{AcaciaCompositeFeature, AcaciaTonemapFeature};
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};

#[test]
fn unlit_feature_requires_nothing() {
    let feature = AcaciaOpaqueFeature;
    let requires = feature.requires();
    assert!(requires.is_empty());
}

#[test]
fn unlit_feature_produces_hdr_and_depth() {
    let feature = AcaciaOpaqueFeature;
    let produces = feature.produces();
    assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
    assert!(produces.contains(&PipelineSlot::Depth("depth".into())));
}

#[test]
fn frame_graph_pass_order() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&AcaciaOpaqueFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(names, vec!["unlit_forward", "tonemap", "composite"]);
}

#[test]
fn transparent_feature_adds_its_pass() {
    let mut graph = RhiRenderGraph::new(64, 64);
    let world = World::new();
    acacia_render::engine::run_feature_passes(&AcaciaOpaqueFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTransparentFeature, &mut graph, &world);
    assert_eq!(
        acacia_render::debug::pass_names(&graph),
        ["unlit_forward", "transparent"]
    );
}

#[test]
fn pipeline_validates_with_pbr_and_unlit() {
    use crate::pbr_features::{AcaciaDeferredLightingFeature, AcaciaGBufferFeature};
    let mut pipeline = acacia_render::AcaciaRenderer::new();
    pipeline.add_feature(Box::new(AcaciaGBufferFeature));
    pipeline.add_feature(Box::new(AcaciaDeferredLightingFeature));
    pipeline.add_feature(Box::new(AcaciaOpaqueFeature));
    pipeline.add_feature(Box::new(AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn no_visible_entities_no_crash() {
    let mut graph = RhiRenderGraph::new(64, 64);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&AcaciaOpaqueFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("should compile with empty world");
    assert_eq!(compiled.pass_order.len(), 3);
}

#[test]
fn depth_normal_prepass_feature_adds_pass_and_opaque_predicates_filter_draws() {
    use crate::draw::{DrawCommand, MaterialPassBindGroups};
    use crate::pbr_features::AcaciaDepthNormalPrepassFeature;
    use acacia_core::AssetId;
    use acacia_gpu::{GpuBindGroupId, GpuBufferId};
    use acacia_mesh::MeshVertexAttributes;
    use acacia_render3d::{GpuMesh, MaterialId};
    use glam::{Mat4, Vec3};

    let mut graph = RhiRenderGraph::new(64, 64);
    let world = World::new();
    acacia_render::engine::run_feature_passes(&AcaciaDepthNormalPrepassFeature, &mut graph, &world);
    assert_eq!(acacia_render::debug::pass_names(&graph), ["depth_normal_prepass"]);

    let make_cmd = |material_passes, instances, crossfade| DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        slot: 0,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        shader: crate::draw::DrawShader::Builtin,
        material_passes,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        sort_key: crate::SortKey::encode(0, 0, 0, 1),
        crossfade,
        double_sided: false,
        instances,
        pipeline_override: None,
        lod_fade: 0.0,
    };
    let cmd = make_cmd(MaterialPassMask::FORWARD, None, true);
    let static_cmd = make_cmd(
        MaterialPassMask::FORWARD,
        Some(acacia_render3d::InstanceRange { first: 0, count: 2 }),
        true,
    );

    assert!(opaque::forward_draws::crossfades_lit_command(&cmd));
    assert!(!opaque::forward_draws::crossfades_lit_command(&static_cmd));
    assert!(!opaque::forward_draws::crossfades_lit_command(&make_cmd(
        MaterialPassMask::FORWARD,
        None,
        false,
    )));
}
