#[test]
fn apply_config_applies_render_target_settings() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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
fn apply_config_rejects_noncanonical_render_target_format_token() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRendererAsset3D"

[render_target]
hdr_format = "Rgba16Float"
"#;

    let status =
        unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

    assert_eq!(status, StatusCode::InvalidArgument);
    clear_world_ptr();
}

#[test]
fn apply_config_accepts_supported_msaa_sample_count() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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

    let config = br#"type = "AcaciaRendererAsset3D"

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
fn apply_config_rejects_removed_volumetric_feature_without_replacing_pipeline() {
    let configs: [&[u8]; 2] = [
        br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::volumetric"
enabled = true
"#,
        br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::volumetric"
enabled = false
"#,
    ];

    for config in configs {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let status = unsafe {
            acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32)
        };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");
        clear_world_ptr();
    }
}

#[test]
fn apply_config_invalid_feature_dependencies_return_invalid_argument_without_replacing_pipeline() {
    let mut world = setup_populated();
    set_world_ptr(&mut world as *mut World);

    let config = br#"type = "AcaciaRendererAsset3D"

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
fn apply_config_invalid_binary_returns_invalid_argument() {
    let mut world = setup_empty();
    set_world_ptr(&mut world as *mut World);

    let config = b"[[features]\nid = ";
    let status = unsafe {
        super::acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32)
    };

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

    let config = br#"type = "AcaciaRendererAsset3D"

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
