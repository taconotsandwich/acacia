#[test]
fn apply_config_applies_shadow_and_tonemap_settings() {
    let mut world = setup_empty();
    enter_world(&mut world, |scope| {

        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { atlas_size = 4096, cascade_count = 3, max_distance = 250.0, depth_bias = 0.01, slope_bias = 0.02, normal_bias = 0.03, filter = 2, cascade_split_lambda = 0.75, quality = 2 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
settings = { contrast = 1.2 }
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 3);
        assert_eq!(feature_id(0), "acacia::shadow_csm");
        assert_eq!(feature_id(1), "acacia::opaque_unlit");
        assert_eq!(feature_id(2), "acacia::tonemap");

        scope.with_mut(|world| {
            let shadow_config = world.resource::<ShadowConfig>();
            assert_eq!(shadow_config.atlas_size, 4096);
            assert_eq!(shadow_config.cascade_count, 3);
            assert_eq!(shadow_config.max_distance, 250.0);
            assert_eq!(shadow_config.depth_bias, 0.01);
            assert_eq!(shadow_config.slope_bias, 0.02);
            assert_eq!(shadow_config.normal_bias, 0.03);
            assert_eq!(shadow_config.filter, acacia_light3d::shadow::ShadowFilter::Pcss);
            assert_eq!(shadow_config.cascade_split_lambda, 0.75);
            assert_eq!(shadow_config.quality, ShadowQuality::High);
        });

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_invalid_shadow_setting_returns_invalid_argument() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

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

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_disabled_shadow_removes_shadow_config() {
    let mut world = setup_empty();
    world.insert_resource(ShadowConfig::default());
    enter_world(&mut world, |scope| {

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
        scope.with_mut(|world| assert!(world.get_resource::<ShadowConfig>().is_none()));

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_invalid_feature_setting_returns_invalid_argument() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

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

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_unknown_feature_returns_invalid_argument_without_replacing_pipeline() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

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

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_applies_motion_blur_and_its_enabled_state() {
    assert_config_applies_registered_effect(
        "acacia::motion_blur",
        "{ amount = 0.35, max_blur_radius = 0.02, sample_count = 12 }",
    );
}

#[test]
fn apply_config_applies_volumetric_fog_and_its_enabled_state() {
    assert_config_applies_registered_effect(
        "acacia::volumetric",
        "{ grid_width = 80, grid_height = 45, depth_slices = 32 }",
    );
}

fn assert_config_applies_registered_effect(id: &str, settings: &str) {
    for enabled in [false, true] {
        let mut world = setup_empty();
        enter_world(&mut world, |_| {
            let config = format!(
                r#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::light_clusters"
enabled = true

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "{id}"
enabled = {enabled}
settings = {settings}

[[features]]
id = "acacia::tonemap"
enabled = true
"#
            );
            let status = unsafe {
                acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32)
            };
            assert_eq!(status, StatusCode::Ok, "{id}, enabled={enabled}");
            assert_eq!(acacia_render_pipeline_get_feature_count(), 4);
            assert_eq!(feature_id(2), id);
            assert_eq!(
                acacia_render_pipeline_get_feature_enabled(2),
                u8::from(enabled)
            );
        })
        .expect("no world is bound");
    }
}

#[test]
fn apply_config_invalid_feature_dependencies_return_invalid_argument_without_replacing_pipeline() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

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

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_invalid_binary_returns_invalid_argument() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {

        let config = b"[[features]\nid = ";
        let status = unsafe {
            super::acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32)
        };

        assert_eq!(status, StatusCode::InvalidArgument);

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_rejects_abstract_renderer_asset_type() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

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

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_no_world_returns_internal_error() {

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


#[test]
fn rejected_sky_content_keeps_the_pipeline_and_scene_sky_unchanged() {
    use acacia_render3d::{AuthoredSkyCubemap, SkyCubemapSource};
    for settings in ["{ intensity = 2.0 }", "{ face_px = 'project://assets/sky/px.png' }"] {
        let mut world = setup_populated();
        let sky = SkyCubemapSource {
            faces: std::array::from_fn(|index| acacia_core::AssetId::from_stable_name(&format!("test://sky/{index}"))),
            luminance: 3.0, rotation: 45.0,
        };
        world.insert_resource(AuthoredSkyCubemap(Some(sky)));
        enter_world(&mut world, |scope| {
            let source = format!(
                r#"type = "AcaciaRendererAsset3D"
[[features]]
id = "acacia::opaque_unlit"
[[features]]
id = "acacia::sky"
settings = {settings}
[[features]]
id = "acacia::tonemap"
"#
            );
            assert_eq!(
                unsafe {
                    acacia_render_pipeline_apply_config(source.as_ptr(), source.len() as i32)
                },
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
            assert_eq!(feature_id(0), "acacia::opaque");
            scope.with_mut(|world| assert_eq!(world.resource::<AuthoredSkyCubemap>().0, Some(sky)));
        })
        .expect("no world is bound");
    }
}
