use std::sync::Arc;

use acacia_core::ShaderBackend;
use acacia_gpu::{BindGroupStore, BufferStore, SamplerCache, TextureStore};
use acacia_light3d::shadow::ShadowConfig;
use acacia_material::{
    DefaultMaterialBindGroups, DeferredLightingPipelineRes, LitPipelineRes, MaterialBindGroupStore, PbrPipelineRes,
    ShadowDepthPipelineRes, StylizedPipelineRes, UnlitPipelineRes,
};
use acacia_render::RenderTargetSettings;
use acacia_rendering_ffi::render_pipeline::acacia_render_pipeline_apply_config;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_shader::ShaderVariantCache;

fn material_shader_library() -> Arc<acacia_shader::ShaderLibrary> {
    let backend = ShaderBackend::native_for_target_os(std::env::consts::OS);
    Arc::new(
        acacia_shader_aot::build_shader_library(
            &[
                ("acacia-material", acacia_material::SHADER_VARIANT_SETS),
                ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
                ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
            ],
            &[backend],
        )
        .expect("build baked material shader library"),
    )
}

/// A script that replaces the 3D renderer with one whose shadows differ
/// makes them the world's, and the material pipelines are built again for
/// them on the device.
#[test]
fn applying_a_renderer_with_shadows_rebuilds_the_material_pipelines() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    // The plugin registers its features and settings hook without a device;
    // the device comes after, so only the apply builds the pipelines. The
    // renderer replaced is empty, so no plugin pass is carried into it.
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_material::UnlitPlugin);
    app.world.insert_resource(acacia_render::AcaciaRenderer::new());
    app.world.insert_resource(gpu);
    app.world.insert_resource(BufferStore::new());
    app.world.insert_resource(TextureStore::new());
    app.world.insert_resource(BindGroupStore::new());
    app.world.insert_resource(SamplerCache::new());
    app.world
        .insert_resource(ShaderVariantCache::new(material_shader_library()));
    app.world.insert_resource(RenderTargetSettings::default());
    assert!(app.world.get_resource::<UnlitPipelineRes>().is_none());

    let config = br#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::shadow"
enabled = true
settings = { atlas_size = 1024, cascade_count = 2 }

[[features]]
id = "acacia::opaque"
enabled = true
"#;
    let value: acacia_binary::Value = toml::from_str(std::str::from_utf8(config).unwrap()).unwrap();
    let payload = acacia_binary::binary_value::encode(&value).unwrap();
    enter_world(&mut app.world, |_| {
        // SAFETY: `payload` is `payload.len()` readable bytes.
        let status = unsafe { acacia_render_pipeline_apply_config(payload.as_ptr(), payload.len() as i32) };
        assert_eq!(status, StatusCode::Ok, "{}", peek_last_error());
    })
    .expect("no world is bound");

    let world = &app.world;
    let shadows = world.resource::<ShadowConfig>();
    assert_eq!((shadows.atlas_size, shadows.cascade_count), (1024, 2));
    assert!(world.get_resource::<DefaultMaterialBindGroups>().is_some());
    assert!(world.get_resource::<MaterialBindGroupStore>().is_some());
    assert!(world.get_resource::<UnlitPipelineRes>().is_some());
    assert!(world.get_resource::<LitPipelineRes>().is_some());
    assert!(world.get_resource::<PbrPipelineRes>().is_some());
    assert!(world.get_resource::<StylizedPipelineRes>().is_some());
    assert!(world.get_resource::<DeferredLightingPipelineRes>().is_some());
    assert!(world.get_resource::<ShadowDepthPipelineRes>().is_some());
}
