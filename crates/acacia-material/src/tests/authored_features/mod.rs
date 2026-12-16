use super::*;
use acacia_binary::Table;
use acacia_render::config::{AcaciaRendererContext, authored_feature_catalog};

#[test]
fn registers_exactly_the_render3d_catalog_features() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);

    // Every catalog feature implemented by `acacia-rendering3d` has a
    // constructor, and no feature implemented by another package does.
    for descriptor in authored_feature_catalog() {
        let expected = descriptor.required_package == "acacia-rendering3d";
        assert_eq!(
            registry.contains(descriptor.feature_id),
            expected,
            "feature {} presence must match its acacia-rendering3d ownership",
            descriptor.feature_id
        );
    }

    // Ids the scripting FFI factory can build but the catalog omits (they are
    // engine-internal, not authorable) must NOT be registered here.
    for id in ["acacia::hiz_build", "acacia::ssr", "acacia::gpu_cull"] {
        assert!(
            !registry.contains(id),
            "{id} is not an authored catalog feature and must not be registered"
        );
    }
}

#[test]
fn constructs_a_feature_from_empty_settings() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);

    let feature = registry
        .construct("acacia::opaque", &Table::new(), AcaciaRendererContext::Renderer3D)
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
                .construct("acacia::sky", &settings, AcaciaRendererContext::Renderer3D)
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
        registry.construct(
            "acacia::temporal_anti_aliasing",
            &settings,
            AcaciaRendererContext::Renderer3D,
        )
    };

    let feature = registry
        .construct(
            "acacia::temporal_anti_aliasing",
            &Table::new(),
            AcaciaRendererContext::Renderer3D,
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
            .construct("acacia::volumetric", &settings, AcaciaRendererContext::Renderer3D)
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
                .construct("acacia::volumetric", &settings, AcaciaRendererContext::Renderer3D)
                .is_err()
        );
    }
}
