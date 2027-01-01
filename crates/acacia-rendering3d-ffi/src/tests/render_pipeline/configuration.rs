#[test]
fn apply_config_applies_shadow_and_tonemap_settings_to_their_features() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {

        let config = br#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::shadow"
enabled = true
settings = { atlas_size = 4096, cascade_count = 3, max_distance = 250.0, depth_bias = 0.01, slope_bias = 0.02, normal_bias = 0.03, filter = 2, cascade_split_lambda = 0.75, quality = 2 }

[[features]]
id = "acacia::opaque"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
settings = { contrast = 1.2 }
"#;

        let status = apply_config(config);

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(feature_count(), 3);
        assert_eq!(feature_id(0), "acacia::shadow");
        assert_eq!(feature_id(1), "acacia::opaque");
        assert_eq!(feature_id(2), "acacia::tonemap");

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_invalid_shadow_setting_returns_invalid_argument() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

        let config = br#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::shadow"
enabled = true
settings = { cascade_count = 9 }
"#;

        let status = apply_config(config);

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_invalid_feature_setting_returns_invalid_argument() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

        let config = br#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::ssao"
enabled = true
settings = { radius = "wide" }
"#;

        let status = apply_config(config);

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_unknown_feature_returns_invalid_argument_without_replacing_pipeline() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {

        let config = br#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::not_registered"
enabled = true
"#;

        let status = apply_config(config);

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_count(), 2);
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
                r#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::light_clusters"
enabled = true

[[features]]
id = "acacia::opaque"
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
            let status = apply_config(config.as_bytes());
            assert_eq!(status, StatusCode::Ok, "{id}, enabled={enabled}");
            assert_eq!(feature_count(), 4);
            assert_eq!(feature_id(2), id);
            assert_eq!(
                feature_enabled(2),
                u8::from(enabled)
            );
        })
        .expect("no world is bound");
    }
}

#[test]
fn apply_config_invalid_feature_dependencies_return_invalid_argument_without_replacing_pipeline() {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::sky",
        display_name: "Sky",
    }));
    world.insert_resource(pipeline);
    world.insert_resource(populated_registry());
    enter_world(&mut world, |_| {
        let config = br#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status = apply_config(config);

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_count(), 1);
        assert_eq!(feature_id(0), "acacia::sky");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_invalid_binary_returns_invalid_argument() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {

        let config = b"[[features]\nid = ";
        let status = apply_binary_config(config);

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
id = "acacia::opaque"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status = apply_config(config);

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_count(), 2);

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_no_world_returns_internal_error() {

    let config = br#"type = "acacia.render.renderer3d"

[[features]]
id = "acacia::opaque"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

    let status = apply_config(config);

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
                r#"type = "acacia.render.renderer3d"
[[features]]
id = "acacia::opaque"
[[features]]
id = "acacia::sky"
settings = {settings}
[[features]]
id = "acacia::tonemap"
"#
            );
            assert_eq!(
                apply_config(source.as_bytes()),
                StatusCode::InvalidArgument
            );
            assert_eq!(feature_count(), 2);
            assert_eq!(feature_id(0), "acacia::opaque");
            scope.with_mut(|world| assert_eq!(world.resource::<AuthoredSkyCubemap>().0, Some(sky)));
        })
        .expect("no world is bound");
    }
}
