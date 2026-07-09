use acacia_material::SkyboxCubemapConfig;
use acacia_render::feature::PipelineSlot;
use acacia_render::shadow::{ShadowConfig, ShadowQuality};
use acacia_render::RenderTargetSettings;
use acacia_render::{RenderFeature, RenderGraph, RenderPipeline};

use super::*;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;

struct TestFeature {
    id: &'static str,
    display_name: &'static str,
}

impl RenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.display_name
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

fn setup_empty() -> World {
    clear_world_ptr();
    let mut world = World::new();
    world.insert_resource(RenderPipeline::new());
    world
}

fn setup_populated() -> World {
    clear_world_ptr();
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::opaque",
        display_name: "Opaque Pass",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::tonemap",
        display_name: "Tonemapping",
    }));
    world.insert_resource(pipeline);
    world
}

fn feature_id(index: i32) -> String {
    let mut buf = [0u8; 128];
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(index, buf.as_mut_ptr(), buf.len() as i32) };
    assert!(len > 0);
    std::str::from_utf8(&buf[..len as usize])
        .unwrap()
        .to_string()
}

#[test]
fn count_empty_pipeline() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 0);
    clear_world_ptr();
}

#[test]
fn count_populated_pipeline() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    clear_world_ptr();
}

#[test]
fn get_id_valid_index() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);
    let mut buf = [0u8; 64];
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 14);
    assert_eq!(&buf[..len as usize], b"acacia::opaque");
    clear_world_ptr();
}

#[test]
fn get_id_buffer_too_small() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);
    let mut buf = [0u8; 2];
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, -14);
    clear_world_ptr();
}

#[test]
fn get_id_null_buffer() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);
    let len = unsafe { acacia_render_pipeline_get_feature_id(0, std::ptr::null_mut(), 0) };
    assert_eq!(len, -14);
    clear_world_ptr();
}

#[test]
fn get_id_out_of_range() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);
    let mut buf = [0u8; 64];
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(5, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 0);
    clear_world_ptr();
}

#[test]
fn get_name_valid_index() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);
    let mut buf = [0u8; 64];
    let len =
        unsafe { acacia_render_pipeline_get_feature_name(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(&buf[..len as usize], b"Opaque Pass");
    clear_world_ptr();
}

#[test]
fn get_enabled_default_true() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);
    clear_world_ptr();
}

#[test]
fn set_and_get_enabled_round_trip() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let id = b"acacia::opaque";
    let status =
        unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);

    let status =
        unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 1) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);

    let status =
        unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 2) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn set_unknown_id_returns_invalid_argument() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let id = b"nonexistent";
    let status =
        unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn set_null_ptr_returns_invalid_argument() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_render_pipeline_set_feature_enabled(std::ptr::null(), 5, 0) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn all_getters_no_world_return_defaults() {
    clear_world_ptr();
    assert_eq!(acacia_render_pipeline_get_feature_count(), 0);
    let mut buf = [0u8; 64];
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 0);
    let len =
        unsafe { acacia_render_pipeline_get_feature_name(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 0);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);
}

#[test]
fn set_no_world_returns_internal_error() {
    clear_world_ptr();
    let id = b"acacia::opaque";
    let status =
        unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
#[cfg(feature = "acacia-ui")]
fn apply_config_replaces_pipeline_order_and_enabled_state() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = false

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    // The seeded "acacia::tonemap" TestFeature is config-expressible, so
    // the config's instance replaces it; "acacia::opaque" is outside the
    // config vocabulary and is carried over after the configured set.
    assert_eq!(acacia_render_pipeline_get_feature_count(), 5);
    assert_eq!(feature_id(0), "acacia::opaque_unlit");
    assert_eq!(feature_id(1), "acacia::tonemap");
    assert_eq!(feature_id(2), "acacia::ui_overlay");
    assert_eq!(feature_id(3), "acacia::composite");
    assert_eq!(feature_id(4), "acacia::opaque");
    assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(1), 1);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(2), 0);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(3), 1);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(4), 1);

    clear_world_ptr();
}

#[cfg(feature = "acacia-render2d")]
#[test]
fn apply_config_accepts_2d_render_pipeline() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::render2d");
    assert_eq!(feature_id(1), "acacia::composite");

    clear_world_ptr();
}

#[test]
fn apply_config_preserves_plugin_features_with_enabled_state() {
    clear_world_ptr();
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    // Plugin-registered features the config vocabulary cannot express
    // (registered the way TerrainRenderPlugin does), interleaved with a
    // config-expressible feature that the apply must replace, not double.
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::terrain_gbuffer",
        display_name: "Terrain GBuffer",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::skybox",
        display_name: "Old Skybox",
    }));
    pipeline.add_feature_enabled(
        Box::new(TestFeature {
            id: "acacia::terrain_debug_lod",
            display_name: "Terrain Debug LOD",
        }),
        false,
    );
    world.insert_resource(pipeline);
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::skybox"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
    assert_eq!(feature_id(0), "acacia::opaque_unlit");
    assert_eq!(feature_id(1), "acacia::skybox");
    assert_eq!(feature_id(2), "acacia::tonemap");
    assert_eq!(feature_id(3), "acacia::composite");
    // Carried-over plugin features keep relative order and enabled state.
    assert_eq!(feature_id(4), "acacia::terrain_gbuffer");
    assert_eq!(feature_id(5), "acacia::terrain_debug_lod");
    assert_eq!(acacia_render_pipeline_get_feature_enabled(4), 1);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(5), 0);

    clear_world_ptr();
}

#[test]
fn apply_config_accepts_feature_settings() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { atlas_size = 2048, cascade_count = 2, max_distance = 250.0 }

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true
settings = { tile_size = 16, cluster_count_z = 12, max_lights_per_cluster = 32 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
settings = { exposure = 1.25, contrast = 0.9 }

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 5);
    assert_eq!(feature_id(0), "acacia::shadow_csm");
    assert_eq!(feature_id(1), "acacia::forward_plus_lighting");
    assert_eq!(feature_id(2), "acacia::opaque_unlit");
    assert_eq!(feature_id(3), "acacia::tonemap");
    assert_eq!(feature_id(4), "acacia::composite");

    clear_world_ptr();
}

#[test]
fn apply_config_accepts_native_post_feature_settings() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::bloom"
enabled = true
settings = { threshold = 1.25, intensity = 0.9, scatter = 0.35, max_iterations = 5 }

[[features]]
id = "acacia::color_grading"
enabled = true
settings = { mode = 1, post_exposure = 0.5, contrast = 1.1, saturation = 0.8, temperature = -0.2, tint = 0.1 }

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::anti_aliasing"
enabled = true
settings = { mode = 1, quality = 4, sharpness = 0.6 }

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
    assert_eq!(feature_id(0), "acacia::opaque_unlit");
    assert_eq!(feature_id(1), "acacia::bloom");
    assert_eq!(feature_id(2), "acacia::color_grading");
    assert_eq!(feature_id(3), "acacia::tonemap");
    assert_eq!(feature_id(4), "acacia::anti_aliasing");
    assert_eq!(feature_id(5), "acacia::composite");

    clear_world_ptr();
}

#[test]
fn apply_config_accepts_native_decal_feature() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::gbuffer"
enabled = true

[[features]]
id = "acacia::depth_copy"
enabled = true

[[features]]
id = "acacia::decals"
enabled = true

[[features]]
id = "acacia::deferred_lighting"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
    assert_eq!(feature_id(0), "acacia::gbuffer");
    assert_eq!(feature_id(1), "acacia::depth_copy");
    assert_eq!(feature_id(2), "acacia::decals");
    assert_eq!(feature_id(3), "acacia::deferred_lighting");

    clear_world_ptr();
}

#[test]
fn apply_config_accepts_native_indirect_draw_feature() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::indirect_draw"
enabled = true
settings = { max_draws = 512, compact_draws = true }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 4);
    assert_eq!(feature_id(0), "acacia::indirect_draw");
    assert_eq!(feature_id(1), "acacia::opaque_unlit");

    clear_world_ptr();
}

#[test]
fn apply_config_accepts_forward_plus_feature_order() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true
settings = { tile_size = 16, cluster_count_z = 12, max_lights_per_cluster = 32 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 3);
    assert_eq!(feature_id(0), "acacia::forward_plus_lighting");

    clear_world_ptr();
}

#[test]
fn apply_config_rejects_forward_plus_after_opaque() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_rejects_target_only_post_modes() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::color_grading"
enabled = true
settings = { mode = 2 }

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(feature_id(0), "acacia::opaque");

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::anti_aliasing"
enabled = true
settings = { mode = 2 }
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_applies_render_target_settings() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[render_target]
render_scale = 0.75
hdr_format = "rg11b10_ufloat"
ldr_format = "bgra8_unorm"
depth_format = "depth24_plus"
sample_count = 1

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    let target_settings = world.resource::<RenderTargetSettings>();
    assert_eq!(target_settings.render_scale, 0.75);
    assert_eq!(
        target_settings.hdr_format,
        acacia_gpu::TextureFormat::Rg11b10Ufloat
    );
    assert_eq!(
        target_settings.ldr_format,
        acacia_gpu::TextureFormat::Bgra8Unorm
    );
    assert_eq!(
        target_settings.depth_format,
        acacia_gpu::TextureFormat::Depth24Plus
    );
    assert_eq!(target_settings.sample_count, 1);

    clear_world_ptr();
}

#[test]
fn apply_config_invalid_render_target_setting_returns_invalid_argument() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[render_target]
render_scale = 0.0

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_accepts_supported_msaa_sample_count() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[render_target]
sample_count = 4

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    let target_settings = world.resource::<RenderTargetSettings>();
    assert_eq!(target_settings.sample_count, 4);

    clear_world_ptr();
}

#[test]
fn apply_config_rejects_invalid_msaa_sample_count() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[render_target]
sample_count = 3

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_applies_shadow_and_tonemap_settings() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { atlas_size = 4096, cascade_count = 3, max_distance = 250.0, depth_bias = 0.01, slope_bias = 0.02, normal_bias = 0.03, filter_radius = 2, cascade_split_lambda = 0.75, quality = 2 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
settings = { exposure = 1.5, contrast = 1.2 }
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 3);
    assert_eq!(feature_id(0), "acacia::shadow_csm");
    assert_eq!(feature_id(1), "acacia::opaque_unlit");
    assert_eq!(feature_id(2), "acacia::tonemap");

    let shadow_config = world.resource::<ShadowConfig>();
    assert_eq!(shadow_config.atlas_size, 4096);
    assert_eq!(shadow_config.cascade_count, 3);
    assert_eq!(shadow_config.max_distance, 250.0);
    assert_eq!(shadow_config.depth_bias, 0.01);
    assert_eq!(shadow_config.slope_bias, 0.02);
    assert_eq!(shadow_config.normal_bias, 0.03);
    assert_eq!(shadow_config.filter_radius, 2);
    assert_eq!(shadow_config.cascade_split_lambda, 0.75);
    assert_eq!(shadow_config.quality, ShadowQuality::High);

    clear_world_ptr();
}

#[test]
fn apply_config_invalid_shadow_setting_returns_invalid_argument() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { cascade_count = 9 }
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_disabled_shadow_removes_shadow_config() {
    let mut world = setup_empty();
    world.insert_resource(ShadowConfig::default());
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = false
settings = { atlas_size = 4096, cascade_count = 3 }
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 1);
    assert_eq!(feature_id(0), "acacia::shadow_csm");
    assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);
    assert!(world.get_resource::<ShadowConfig>().is_none());

    clear_world_ptr();
}

#[test]
fn apply_config_skybox_faces_insert_cubemap_config() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::skybox"
enabled = true
settings = { intensity = 1.5, face_px = "project://assets/sky/px.png", face_nx = "project://assets/sky/nx.png", face_py = "project://assets/sky/py.png", face_ny = "project://assets/sky/ny.png", face_pz = "project://assets/sky/pz.png", face_nz = "project://assets/sky/nz.png" }

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    let skybox_config = world.resource::<SkyboxCubemapConfig>();
    assert_eq!(skybox_config.faces[0], "project://assets/sky/px.png");
    assert_eq!(skybox_config.faces[5], "project://assets/sky/nz.png");
    assert_eq!(skybox_config.intensity, 1.5);

    clear_world_ptr();
}

#[test]
fn apply_config_skybox_without_faces_removes_cubemap_config() {
    let mut world = setup_empty();
    world.insert_resource(SkyboxCubemapConfig {
        faces: std::array::from_fn(|i| format!("face{i}")),
        intensity: 1.0,
    });
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::skybox"
enabled = true
settings = { intensity = 2.0 }

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::Ok);
    assert!(world.get_resource::<SkyboxCubemapConfig>().is_none());

    clear_world_ptr();
}

#[test]
fn apply_config_partial_skybox_faces_returns_invalid_argument() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::skybox"
enabled = true
settings = { face_px = "project://assets/sky/px.png" }

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_invalid_feature_setting_returns_invalid_argument() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::ssao"
enabled = true
settings = { radius = "wide" }
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_unknown_feature_returns_invalid_argument_without_replacing_pipeline() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::not_registered"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_invalid_feature_dependencies_return_invalid_argument_without_replacing_pipeline() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    assert_eq!(feature_id(0), "acacia::opaque");

    clear_world_ptr();
}

#[test]
fn apply_config_invalid_toml_returns_invalid_argument() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = b"[[features]\nid = ";
    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn apply_config_rejects_abstract_renderer_asset_type() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_render_pipeline_get_feature_count(), 2);

    clear_world_ptr();
}

#[test]
fn apply_config_no_world_returns_internal_error() {
    clear_world_ptr();

    let config = br#"type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InternalError);
}

// --- Additive startup-merge tests --------------------------------------

/// Build a realistic plugin-assembled deferred baseline, including a
/// plugin-only feature (`acacia::lit_gpu_cull`) the builtin factory does not
/// know, to prove the merge preserves it untouched. Mirrors the runtime
/// order: shadow, gbuffer, deferred_lighting, <plugin-only cull>, opaque,
/// skybox, tonemap, optional ui_overlay, composite.
fn baseline_deferred_pipeline() -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::shadow_csm",
        "acacia::gbuffer",
        "acacia::deferred_lighting",
    ] {
        pipeline.add_feature(builtin_feature(id, &toml::Table::new()).unwrap());
    }
    // Plugin-only feature: not authorable, must survive the merge in place.
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::lit_gpu_cull",
        display_name: "Lit GPU Cull",
    }));
    for id in ["acacia::opaque_unlit", "acacia::skybox", "acacia::tonemap"] {
        pipeline.add_feature(builtin_feature(id, &toml::Table::new()).unwrap());
    }
    #[cfg(feature = "acacia-ui")]
    pipeline.add_feature(builtin_feature("acacia::ui_overlay", &toml::Table::new()).unwrap());
    pipeline.add_feature(builtin_feature("acacia::composite", &toml::Table::new()).unwrap());
    pipeline
}

fn pipeline_ids(world: &mut World) -> Vec<String> {
    set_world_ptr(world as *mut World);
    let count = acacia_render_pipeline_get_feature_count();
    let ids = (0..count).map(feature_id).collect();
    clear_world_ptr();
    ids
}

fn world_with_baseline() -> World {
    clear_world_ptr();
    let mut world = World::new();
    world.insert_resource(baseline_deferred_pipeline());
    world
}

#[test]
fn additive_no_features_is_noop() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset""#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(pipeline_ids(&mut world), before);
}

#[test]
fn additive_inserts_absent_bloom_before_tonemap() {
    let mut world = world_with_baseline();

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::bloom"
enabled = true
settings = { threshold = 1.0, intensity = 0.8, scatter = 0.7, max_iterations = 6 }
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let ids = pipeline_ids(&mut world);
    let bloom = ids.iter().position(|id| id == "acacia::bloom").unwrap();
    let tonemap = ids.iter().position(|id| id == "acacia::tonemap").unwrap();
    let skybox = ids.iter().position(|id| id == "acacia::skybox").unwrap();
    // Inserted directly before tonemap, after skybox -- its canonical home.
    assert!(skybox < bloom, "bloom must follow skybox");
    assert!(bloom < tonemap, "bloom must precede tonemap");
    assert_eq!(
        bloom + 1,
        tonemap,
        "bloom must sit immediately before tonemap"
    );
}

#[test]
fn additive_preserves_plugin_features_and_order() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::bloom"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();
    assert_eq!(status, StatusCode::Ok);

    let after = pipeline_ids(&mut world);
    // Every baseline feature is still present, and the plugin-only feature
    // keeps its relative position among the others.
    for id in &before {
        assert!(after.contains(id), "baseline feature {id} dropped");
    }
    let cull_after = after
        .iter()
        .position(|id| id == "acacia::lit_gpu_cull")
        .unwrap();
    let dl_after = after
        .iter()
        .position(|id| id == "acacia::deferred_lighting")
        .unwrap();
    let opaque_after = after
        .iter()
        .position(|id| id == "acacia::opaque_unlit")
        .unwrap();
    assert!(dl_after < cull_after && cull_after < opaque_after);
}

#[test]
fn additive_replaces_present_feature_in_place_with_authored_config() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);
    let shadow_index = before
        .iter()
        .position(|id| id == "acacia::shadow_csm")
        .unwrap();

    set_world_ptr(&mut world as *mut World);
    // Re-author the already-present shadow_csm feature with explicit settings
    // and disable it. shadow_csm produces no slot another feature requires, so
    // the authored disable is valid; the merge must replace it in place.
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::shadow_csm"
enabled = false
settings = { atlas_size = 4096, cascade_count = 3, quality = 2 }
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();
    assert_eq!(status, StatusCode::Ok);

    let after = pipeline_ids(&mut world);
    // Same length (no insert), same position for shadow_csm (replaced in place).
    assert_eq!(after.len(), before.len());
    assert_eq!(
        after.iter().position(|id| id == "acacia::shadow_csm"),
        Some(shadow_index)
    );
    // Authored enabled=false won.
    set_world_ptr(&mut world as *mut World);
    let enabled = acacia_render_pipeline_get_feature_enabled(shadow_index as i32);
    clear_world_ptr();
    assert_eq!(enabled, 0);
}

#[test]
fn additive_replacement_does_not_cross_plugin_only_feature() {
    let mut world = world_with_baseline();

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::deferred_lighting"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();
    assert_eq!(status, StatusCode::Ok);

    let after = pipeline_ids(&mut world);
    let deferred = after
        .iter()
        .position(|id| id == "acacia::deferred_lighting")
        .unwrap();
    let cull = after
        .iter()
        .position(|id| id == "acacia::lit_gpu_cull")
        .unwrap();
    assert!(
        deferred < cull,
        "replacement must not cross plugin-only features: {after:?}"
    );
}

#[test]
fn additive_unknown_feature_id_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::not_a_real_feature"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    // Baseline untouched (planning failed before any mutation).
    assert_eq!(pipeline_ids(&mut world), before);
}

#[test]
fn additive_rendering_path_mismatch_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    // Baseline is deferred; authoring Forward (0) is a loud mismatch.
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 0

[[features]]
id = "acacia::bloom"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(pipeline_ids(&mut world), before);
}

#[test]
fn additive_matching_deferred_path_is_accepted() {
    let mut world = world_with_baseline();

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
}

#[cfg(all(feature = "acacia-render2d", feature = "acacia-ui"))]
#[test]
fn additive_2d_renderer_places_composite_before_swapchain_overlay() {
    clear_world_ptr();
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_tilemap::Render2DFeature::with_target(
        "ldr",
    )));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiOverlayTargetFeature::new(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
    )));
    world.insert_resource(pipeline);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let info = world
        .get_resource::<RenderPipeline>()
        .unwrap()
        .feature_info();
    let ids = info.iter().map(|feature| feature.id).collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
    let overlay = info
        .iter()
        .find(|feature| feature.id == "acacia::ui_overlay")
        .unwrap();
    assert!(overlay
        .requires
        .contains(&PipelineSlot::Color("swapchain".into())));
}

#[cfg(all(feature = "acacia-render2d", feature = "acacia-ui"))]
#[test]
fn additive_2d_renderer_reorders_present_composite_before_swapchain_overlay() {
    clear_world_ptr();
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_tilemap::Render2DFeature::with_target(
        "ldr",
    )));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiOverlayTargetFeature::new(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
    )));
    pipeline.add_feature(Box::new(acacia_material::CompositeFeature));
    world.insert_resource(pipeline);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let info = world
        .get_resource::<RenderPipeline>()
        .unwrap()
        .feature_info();
    let ids = info.iter().map(|feature| feature.id).collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
}

#[test]
fn additive_no_world_returns_internal_error() {
    clear_world_ptr();
    let config = br#"type = "AcaciaRenderer3DAsset""#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn canonical_insert_index_skips_unknown_anchors() {
    // bloom (rank 130) inserts before tonemap (150), after an unknown
    // plugin-only id that must not pull the insertion earlier.
    let existing = [
        "acacia::opaque_unlit",
        "acacia::lit_gpu_cull",
        "acacia::tonemap",
    ];
    let rank = canonical_feature_rank("acacia::bloom").unwrap();
    assert_eq!(canonical_insert_index(&existing, rank), 2);
}
