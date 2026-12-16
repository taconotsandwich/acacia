use std::sync::Arc;

use acacia_core::ShaderBackend;
use acacia_ecs::World;
use acacia_gpu::{BindGroupStore, BufferStore, SamplerCache, TextureStore};
use acacia_material::{
    DefaultMaterialBindGroups, DeferredLightingPipelineRes, LitPipelineRes, MaterialBindGroupStore, PbrPipelineRes,
    ShadowDepthPipelineRes, StylizedPipelineRes, UnlitPipelineRes,
};
use acacia_render::{AcaciaRendererConfig, RenderTargetSettings};
use acacia_shader::ShaderVariantCache;

use crate::render_pipeline::prepare;

fn material_shader_library() -> Arc<acacia_shader::ShaderLibrary> {
    let backend = ShaderBackend::native_for_target_os(std::env::consts::OS);
    Arc::new(
        acacia_shader_aot::build_shader_library(
            &[
                ("acacia-material", acacia_material::SHADER_VARIANT_SETS),
                ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
            ],
            &[backend],
        )
        .expect("build baked material shader library"),
    )
}

#[test]
fn prepare_rebuilds_material_pipeline_resources_when_gpu_is_present() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(TextureStore::new());
    world.insert_resource(BindGroupStore::new());
    world.insert_resource(SamplerCache::new());
    world.insert_resource(ShaderVariantCache::new(material_shader_library()));
    world.insert_resource(RenderTargetSettings::default());

    let config = AcaciaRendererConfig {
        asset_type: None,
        rendering_path: None,
        isometric_angle: None,
        features: Vec::new(),
    };
    let apply = prepare(&config).expect("prepare default pipeline config");
    apply(&mut world);

    assert!(world.get_resource::<DefaultMaterialBindGroups>().is_some());
    assert!(world.get_resource::<MaterialBindGroupStore>().is_some());
    assert!(world.get_resource::<UnlitPipelineRes>().is_some());
    assert!(world.get_resource::<LitPipelineRes>().is_some());
    assert!(world.get_resource::<PbrPipelineRes>().is_some());
    assert!(world.get_resource::<StylizedPipelineRes>().is_some());
    assert!(world.get_resource::<DeferredLightingPipelineRes>().is_some());
    assert!(world.get_resource::<ShadowDepthPipelineRes>().is_some());
}
