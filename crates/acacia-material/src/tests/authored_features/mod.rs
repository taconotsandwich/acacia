use super::*;
use acacia_binary::{Table, Value};
use acacia_light3d::shadow::{ShadowConfig, ShadowFilter, ShadowQuality};
use acacia_render::config::RenderFeatureDescriptor;
use acacia_render::engine::NativeRenderFeature;
use acacia_render::{AcaciaRenderFeatureConfig, AcaciaRenderer, AcaciaRendererConfig, CameraRenderers};

fn registry() -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    registry
}

#[test]
fn registers_the_3d_features_for_3d_renderers_by_their_asset_types() {
    let registry = registry();
    let described: Vec<_> = registry
        .descriptors()
        .iter()
        .map(|descriptor| (descriptor.id(), descriptor.asset_type()))
        .collect();

    assert_eq!(
        described,
        [
            ("acacia::contact_shadow", "acacia.render3d.contactshadowfeature"),
            ("acacia::decal", "acacia.render3d.decalfeature"),
            ("acacia::deferred_lighting", "acacia.render3d.deferredlightingfeature"),
            ("acacia::depth_copy", "acacia.render3d.depthcopyfeature"),
            ("acacia::depth_of_field", "acacia.render3d.depthoffieldfeature"),
            ("acacia::gbuffer", "acacia.render3d.gbufferfeature"),
            ("acacia::indirect_draw", "acacia.render3d.indirectdrawfeature"),
            ("acacia::light_clusters", "acacia.render3d.lightclustersfeature"),
            ("acacia::motion_blur", "acacia.render3d.motionblurfeature"),
            ("acacia::opaque", "acacia.render3d.opaquefeature"),
            ("acacia::shadow", "acacia.render3d.shadowfeature"),
            ("acacia::sky", "acacia.render3d.skyfeature"),
            ("acacia::ssao", "acacia.render3d.ssaofeature"),
            ("acacia::subsurface", "acacia.render3d.subsurfacefeature"),
            (
                "acacia::temporal_anti_aliasing",
                "acacia.render3d.temporalantialiasingfeature"
            ),
            ("acacia::transparent", "acacia.render3d.transparentfeature"),
            ("acacia::volumetric", "acacia.render3d.volumetricfeature"),
        ]
    );
    for descriptor in registry.descriptors() {
        assert_eq!(descriptor.kinds(), [CameraSourceKind::Camera3D], "{}", descriptor.id());
        let feature = registry
            .construct(descriptor.id(), &Table::new(), CameraSourceKind::Camera3D)
            .expect("constructs from its schema's defaults");
        assert_eq!(
            **descriptor.settings_schema(),
            feature.settings_schema(),
            "{}",
            feature.id()
        );
        assert_eq!(
            (descriptor.event(), descriptor.order()),
            (feature.event(), feature.order()),
            "{}",
            feature.id()
        );
    }
    // Engine-internal features are not authored.
    for id in ["acacia::hiz_build", "acacia::ssr", "acacia::gpu_cull"] {
        assert!(!registry.contains(id), "{id}");
    }
}

#[test]
fn the_features_zones_blend_declare_their_overrides() {
    let registry = registry();
    let zone = |id| registry.descriptor(id).and_then(RenderFeatureDescriptor::zone_override);

    assert_eq!(zone("acacia::contact_shadow"), Some("acacia.material.ContactShadow"));
    assert_eq!(zone("acacia::depth_of_field"), Some("acacia.post.DepthOfField"));
    assert_eq!(zone("acacia::motion_blur"), Some("acacia.post.MotionBlur"));
    assert_eq!(zone("acacia::shadow"), None);
}

fn shadow_settings(entries: &[(&str, Value)]) -> Table {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

fn shadow_config(entries: &[(&str, Value)]) -> ShadowConfig {
    let schema = std::sync::Arc::new(AcaciaShadowFeature.settings_schema());
    let block = acacia_render::config::settings::settings_block(&schema, &shadow_settings(entries)).unwrap();
    crate::shadow_feature::shadow_config(&block).unwrap()
}

#[test]
fn shadow_settings_left_unset_take_their_quality_default() {
    let high = shadow_config(&[("quality", Value::Integer(2))]);
    assert_eq!(high.quality, ShadowQuality::High);
    assert_eq!(
        (high.cascade_count, high.atlas_size, high.max_distance),
        (3, 4096, 1500.0)
    );
    let low = shadow_config(&[("quality", Value::Integer(0)), ("cascade_count", Value::Integer(2))]);
    assert_eq!((low.cascade_count, low.atlas_size, low.max_distance), (2, 1024, 250.0));
    let ultra = shadow_config(&[("quality", Value::Integer(3)), ("filter", Value::Integer(2))]);
    assert_eq!(
        (ultra.cascade_count, ultra.atlas_size, ultra.max_distance),
        (4, 8192, 2500.0)
    );
    assert_eq!(ultra.filter, ShadowFilter::Pcss);
    let medium = shadow_config(&[]);
    assert_eq!(medium.quality, ShadowQuality::Medium);
    assert_eq!((medium.cascade_count, medium.max_distance), (2, 1000.0));
    assert_eq!(medium.filter, ShadowFilter::Pcf);

    let set = shadow_config(&[
        ("atlas_size", Value::Integer(512)),
        ("max_distance", Value::Integer(40)),
        ("depth_bias", Value::Float(0.25)),
        ("slope_bias", Value::Float(2.0)),
        ("normal_bias", Value::Float(0.5)),
        ("filter", Value::Integer(0)),
        ("cascade_split_lambda", Value::Float(0.75)),
    ]);
    assert_eq!(set.atlas_size, 512);
    assert_eq!(set.max_distance, 40.0);
    assert_eq!((set.depth_bias, set.slope_bias, set.normal_bias), (0.25, 2.0, 0.5));
    assert_eq!(set.filter, ShadowFilter::Hard);
    assert_eq!(set.cascade_split_lambda, 0.75);
}

#[test]
fn shadow_settings_outside_the_schema_are_refused() {
    let registry = registry();
    for (key, value) in [
        ("max_distance", Value::Float(0.0)),
        ("cascade_count", Value::Integer(5)),
        ("filter", Value::Integer(3)),
        ("quality", Value::Integer(4)),
        ("atlas_size", Value::Integer(0)),
    ] {
        let settings = shadow_settings(&[(key, value)]);
        assert!(
            registry
                .construct("acacia::shadow", &settings, CameraSourceKind::Camera3D)
                .is_err(),
            "accepted {key}"
        );
    }
}

fn renderer_with_shadow(enabled: bool, settings: Table) -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".to_owned()),
        rendering_path: None,
        settings: Table::new(),
        features: vec![AcaciaRenderFeatureConfig {
            id: "acacia::shadow".to_owned(),
            enabled,
            settings,
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    }
}

#[test]
fn a_3d_renderer_applies_its_enabled_shadow_settings_to_the_world() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::UnlitPlugin);
    let world = &mut app.world;
    assert!(world.get_resource::<CameraRenderers>().is_some());

    let disabled = renderer_with_shadow(false, shadow_settings(&[("cascade_count", Value::Integer(1))]));
    acacia_render::config::apply_renderer_settings(world, CameraSourceKind::Camera3D, &disabled);
    assert!(
        world.get_resource::<ShadowConfig>().is_none(),
        "a disabled shadow feature applies nothing"
    );

    let enabled = renderer_with_shadow(true, shadow_settings(&[("cascade_count", Value::Integer(1))]));
    acacia_render::config::apply_renderer_settings(world, CameraSourceKind::Camera3D, &enabled);
    assert_eq!(world.resource::<ShadowConfig>().cascade_count, 1);

    let without = AcaciaRendererConfig {
        features: Vec::new(),
        ..enabled
    };
    acacia_render::config::apply_renderer_settings(world, CameraSourceKind::Camera3D, &without);
    assert_eq!(
        world.resource::<ShadowConfig>().cascade_count,
        1,
        "a renderer without shadows leaves the world's"
    );
}

#[test]
fn a_3d_pipeline_that_draws_no_shadow_pass_leaves_the_world_no_shadow_configuration() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::UnlitPlugin);
    let world = &mut app.world;
    let enabled = renderer_with_shadow(true, shadow_settings(&[("cascade_count", Value::Integer(1))]));
    let disabled = renderer_with_shadow(false, Table::new());
    let without = AcaciaRendererConfig {
        features: Vec::new(),
        ..enabled.clone()
    };
    let apply = |world: &mut acacia_ecs::World, config: &AcaciaRendererConfig| {
        acacia_render::config::apply_renderer_settings(world, CameraSourceKind::Camera3D, config);
        world.get_resource::<ShadowConfig>().is_some()
    };

    assert!(apply(world, &enabled));
    world
        .resource_mut::<AcaciaRenderer>()
        .set_feature_enabled("acacia::shadow", false);
    assert!(
        !apply(world, &disabled),
        "a renderer that turns the shadow pass off draws no shadows"
    );

    assert!(apply(world, &enabled));
    world.resource_mut::<AcaciaRenderer>().remove_feature("acacia::shadow");
    assert!(
        !apply(world, &without),
        "a pipeline replaced without the shadow pass draws no shadows"
    );

    world.insert_resource(AcaciaRenderer::new());
    world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(crate::AcaciaShadowFeature));
    assert!(apply(world, &enabled));
    world
        .resource_mut::<CameraRenderers>()
        .insert_kind(CameraSourceKind::Camera3D, AcaciaRenderer::new());
    assert!(
        !apply(world, &without),
        "Camera3D draws with its own pipeline, which has no shadow pass"
    );
}

#[test]
fn the_temporal_resolve_is_the_default_the_screen_space_anti_aliasing_replaces() {
    let registry = registry();
    let temporal = registry.descriptor("acacia::temporal_anti_aliasing").unwrap();
    assert_eq!(temporal.yields_to(), Some("acacia::anti_aliasing"));
    assert_eq!(temporal.kinds(), [CameraSourceKind::Camera3D]);
}

#[test]
fn describes_the_settings_of_a_3d_renderer_as_none() {
    let registry = registry();
    let settings = registry.renderer_settings(CameraSourceKind::Camera3D).unwrap();
    assert_eq!(settings.type_name, "acacia.render.renderer3d");
    assert!(settings.fields.is_empty());
    assert!(registry.renderer_settings(CameraSourceKind::Camera2D).is_none());
}

#[test]
fn constructs_a_feature_from_empty_settings() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);

    let feature = registry
        .construct("acacia::opaque", &Table::new(), CameraSourceKind::Camera3D)
        .expect("opaque_unlit constructs from empty settings");
    assert_eq!(feature.id(), "acacia::opaque");
}

#[test]
fn sky_capability_rejects_scene_content_in_baked_settings() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    for key in [
        "face_px",
        "face_nx",
        "face_py",
        "face_ny",
        "face_pz",
        "face_nz",
        "intensity",
        "luminance",
    ] {
        let settings = Table::from([(key.into(), acacia_binary::Value::Float(1.0))]);
        assert!(
            registry
                .construct("acacia::sky", &settings, CameraSourceKind::Camera3D)
                .is_err(),
            "accepted {key}"
        );
    }
}

#[test]
fn temporal_aa_takes_its_authored_settings_in_range() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let construct = |key: &str, value: acacia_binary::Value| {
        let settings = Table::from([(key.into(), value)]);
        registry.construct("acacia::temporal_anti_aliasing", &settings, CameraSourceKind::Camera3D)
    };

    let feature = registry
        .construct(
            "acacia::temporal_anti_aliasing",
            &Table::new(),
            CameraSourceKind::Camera3D,
        )
        .expect("temporal_aa constructs from empty settings");
    assert_eq!(feature.id(), "acacia::temporal_anti_aliasing");
    assert!(construct("quality", acacia_binary::Value::Integer(2)).is_ok());
    assert!(construct("quality", acacia_binary::Value::Integer(3)).is_err());
    assert!(construct("sharpness", acacia_binary::Value::Float(1.5)).is_err());
    assert!(construct("current_frame_weight", acacia_binary::Value::Float(0.0)).is_err());
    assert!(construct("anti_flicker", acacia_binary::Value::Float(-0.5)).is_err());
}

#[test]
fn volumetric_constructor_accepts_quality_and_rejects_scene_content() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let settings = Table::from([("depth_slices".into(), acacia_binary::Value::Integer(40))]);
    assert!(
        registry
            .construct("acacia::volumetric", &settings, CameraSourceKind::Camera3D)
            .is_ok()
    );
    for (field, value) in [
        ("density", 1),
        ("anisotropy", 0),
        ("depth_slices", 0),
        ("grid_width", 257),
    ] {
        let settings = Table::from([(field.into(), acacia_binary::Value::Integer(value))]);
        assert!(
            registry
                .construct("acacia::volumetric", &settings, CameraSourceKind::Camera3D)
                .is_err()
        );
    }
}
