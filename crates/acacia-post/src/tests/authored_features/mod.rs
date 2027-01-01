use acacia_binary::{Table, Value};
use acacia_render::CameraSourceKind;
use acacia_render::config::{FeatureSettingError, RenderConfigError, RenderFeatureDescriptor};
use acacia_render::engine::NativeRenderFeature;

use super::*;
use crate::{AntiAliasingMode, ColorGradingMode};

fn registry() -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    registry
}

#[test]
fn registers_the_post_effects_for_both_camera_kinds_by_their_asset_types() {
    let registry = registry();
    let described: Vec<_> = registry
        .descriptors()
        .iter()
        .map(|descriptor| (descriptor.id(), descriptor.asset_type()))
        .collect();

    assert_eq!(
        described,
        [
            ("acacia::anti_aliasing", "acacia.post.antialiasingfeature"),
            ("acacia::bloom", "acacia.post.bloomfeature"),
            ("acacia::color_grading", "acacia.post.colorgradingfeature"),
            ("acacia::composite", "acacia.post.compositefeature"),
            ("acacia::tonemap", "acacia.post.tonemapfeature"),
        ]
    );
    for descriptor in registry.descriptors() {
        assert!(descriptor.serves(CameraSourceKind::Camera3D), "{}", descriptor.id());
        assert!(descriptor.serves(CameraSourceKind::Camera2D), "{}", descriptor.id());
    }
}

#[test]
fn each_descriptor_declares_what_its_feature_does() {
    let registry = registry();
    for descriptor in registry.descriptors() {
        let feature = registry
            .construct(descriptor.id(), &Table::new(), CameraSourceKind::Camera2D)
            .expect("constructs from its schema's defaults");
        assert_eq!(feature.id(), descriptor.id());
        assert_eq!(
            **descriptor.settings_schema(),
            feature.settings_schema(),
            "{}",
            feature.id()
        );
        assert_eq!(descriptor.event(), feature.event(), "{}", feature.id());
        assert_eq!(descriptor.order(), feature.order(), "{}", feature.id());
        assert_eq!(
            descriptor.rendering_paths(),
            feature.rendering_paths(),
            "{}",
            feature.id()
        );
    }
}

#[test]
fn the_effects_zones_blend_declare_their_overrides() {
    let registry = registry();
    let zone = |id| registry.descriptor(id).and_then(RenderFeatureDescriptor::zone_override);

    assert_eq!(zone("acacia::bloom"), Some("acacia.post.Bloom"));
    assert_eq!(zone("acacia::color_grading"), Some("acacia.post.ColorGrading"));
    assert_eq!(zone("acacia::tonemap"), Some("acacia.post.Tonemap"));
    assert_eq!(zone("acacia::anti_aliasing"), None);
    assert_eq!(zone("acacia::composite"), None);
}

#[test]
fn the_schema_defaults_are_those_a_feature_asset_saves() {
    let registry = registry();
    let defaults = |id| {
        let descriptor = registry.descriptor(id).expect("registered");
        acacia_render::config::settings::settings_table(&descriptor.settings_block(&Table::new()).unwrap()).unwrap()
    };

    let bloom = defaults("acacia::bloom");
    assert_eq!(bloom.get("threshold"), Some(&Value::Float(1.0)));
    assert_eq!(bloom.get("intensity"), Some(&Value::Float(f64::from(0.8_f32))));
    assert_eq!(bloom.get("scatter"), Some(&Value::Float(f64::from(0.7_f32))));
    assert_eq!(bloom.get("max_iterations"), Some(&Value::Integer(6)));
    let grading = defaults("acacia::color_grading");
    assert_eq!(grading.get("mode"), Some(&Value::Integer(1)));
    assert_eq!(grading.get("lut"), Some(&Value::String(String::new())));
    let anti_aliasing = defaults("acacia::anti_aliasing");
    assert_eq!(anti_aliasing.get("mode"), Some(&Value::Integer(1)));
    assert_eq!(anti_aliasing.get("quality"), Some(&Value::Integer(2)));
    assert_eq!(anti_aliasing.get("sharpness"), Some(&Value::Float(f64::from(0.2_f32))));
    assert_eq!(defaults("acacia::tonemap").get("contrast"), Some(&Value::Float(1.0)));
    assert!(defaults("acacia::composite").is_empty());
}

#[test]
fn a_feature_built_in_code_holds_the_settings_a_new_feature_asset_saves() {
    let registry = registry();
    let defaults = |id| {
        let descriptor = registry.descriptor(id).expect("registered");
        acacia_render::config::settings::settings_table(&descriptor.settings_block(&Table::new()).unwrap()).unwrap()
    };
    let float = |value: f32| Some(Value::Float(f64::from(value)));

    let bloom = AcaciaBloomFeature::new();
    let saved = defaults("acacia::bloom");
    assert_eq!(saved.get("threshold").cloned(), float(bloom.threshold()));
    assert_eq!(saved.get("intensity").cloned(), float(bloom.intensity()));
    assert_eq!(saved.get("scatter").cloned(), float(bloom.scatter()));
    assert_eq!(
        saved.get("max_iterations").cloned(),
        Some(Value::Integer(i64::from(bloom.max_iterations())))
    );

    let grading = AcaciaColorGradingFeature::new();
    let saved = defaults("acacia::color_grading");
    assert_eq!(saved.get("mode"), Some(&Value::Integer(1)));
    assert_eq!(grading.mode(), ColorGradingMode::Simple);
    assert_eq!(saved.get("post_exposure").cloned(), float(grading.post_exposure()));
    assert_eq!(saved.get("contrast").cloned(), float(grading.contrast()));
    assert_eq!(saved.get("saturation").cloned(), float(grading.saturation()));
    assert_eq!(saved.get("temperature").cloned(), float(grading.temperature()));
    assert_eq!(saved.get("tint").cloned(), float(grading.tint()));

    let tonemap = AcaciaTonemapFeature::new();
    assert_eq!(
        defaults("acacia::tonemap").get("contrast").cloned(),
        float(tonemap.contrast())
    );

    let anti_aliasing = AcaciaAntiAliasingFeature::new();
    let saved = defaults("acacia::anti_aliasing");
    assert_eq!(saved.get("mode"), Some(&Value::Integer(1)));
    assert_eq!(anti_aliasing.mode(), AntiAliasingMode::Fxaa);
    assert_eq!(
        saved.get("quality").cloned(),
        Some(Value::Integer(i64::from(anti_aliasing.quality())))
    );
    assert_eq!(saved.get("sharpness").cloned(), float(anti_aliasing.sharpness()));
}

#[test]
fn applied_settings_reach_the_feature() {
    let mut bloom = AcaciaBloomFeature::new();
    let schema = std::sync::Arc::new(bloom.settings_schema());
    let settings = Table::from([
        ("threshold".to_owned(), Value::Float(0.25)),
        ("intensity".to_owned(), Value::Float(1.5)),
        ("scatter".to_owned(), Value::Float(0.5)),
        ("max_iterations".to_owned(), Value::Integer(3)),
    ]);
    bloom
        .apply_settings(&acacia_render::config::settings::settings_block(&schema, &settings).unwrap())
        .unwrap();
    assert_eq!(
        (
            bloom.threshold(),
            bloom.intensity(),
            bloom.scatter(),
            bloom.max_iterations()
        ),
        (0.25, 1.5, 0.5, 3)
    );

    let mut grading = AcaciaColorGradingFeature::new();
    let schema = std::sync::Arc::new(grading.settings_schema());
    let settings = Table::from([
        ("mode".to_owned(), Value::Integer(0)),
        ("post_exposure".to_owned(), Value::Float(1.0)),
        ("contrast".to_owned(), Value::Float(1.5)),
        ("saturation".to_owned(), Value::Float(0.5)),
        ("temperature".to_owned(), Value::Float(0.25)),
        ("tint".to_owned(), Value::Float(-0.25)),
    ]);
    grading
        .apply_settings(&acacia_render::config::settings::settings_block(&schema, &settings).unwrap())
        .unwrap();
    assert_eq!(grading.mode(), ColorGradingMode::Off);
    assert_eq!(
        (
            grading.post_exposure(),
            grading.contrast(),
            grading.saturation(),
            grading.temperature(),
            grading.tint()
        ),
        (1.0, 1.5, 0.5, 0.25, -0.25)
    );

    let mut tonemap = AcaciaTonemapFeature::new();
    let schema = std::sync::Arc::new(tonemap.settings_schema());
    let settings = Table::from([("contrast".to_owned(), Value::Float(1.25))]);
    tonemap
        .apply_settings(&acacia_render::config::settings::settings_block(&schema, &settings).unwrap())
        .unwrap();
    assert_eq!(tonemap.contrast(), 1.25);

    let mut anti_aliasing = AcaciaAntiAliasingFeature::new();
    let schema = std::sync::Arc::new(anti_aliasing.settings_schema());
    let settings = Table::from([
        ("mode".to_owned(), Value::Integer(0)),
        ("quality".to_owned(), Value::Integer(4)),
        ("sharpness".to_owned(), Value::Float(0.75)),
    ]);
    anti_aliasing
        .apply_settings(&acacia_render::config::settings::settings_block(&schema, &settings).unwrap())
        .unwrap();
    assert_eq!(
        (anti_aliasing.mode(), anti_aliasing.quality(), anti_aliasing.sharpness()),
        (AntiAliasingMode::None, 4, 0.75)
    );
}

#[test]
fn a_lookup_table_or_a_mode_outside_the_schema_is_refused() {
    let registry = registry();
    let lut = Table::from([(
        "lut".to_owned(),
        Value::String("6f1c3a52-7b5e-4c1d-9f0a-2b8e4d6c1a90".to_owned()),
    )]);
    let error = registry
        .construct("acacia::color_grading", &lut, CameraSourceKind::Camera3D)
        .map(|_| ())
        .unwrap_err();
    assert!(
        matches!(
            &error,
            RenderConfigError::InvalidFeatureSettings {
                source: FeatureSettingError::UnsupportedValue { key, .. },
                ..
            } if key == "lut"
        ),
        "{error}"
    );

    for (id, mode) in [("acacia::color_grading", 2), ("acacia::anti_aliasing", 2)] {
        let error = registry
            .construct(
                id,
                &Table::from([("mode".to_owned(), Value::Integer(mode))]),
                CameraSourceKind::Camera3D,
            )
            .map(|_| ())
            .unwrap_err();
        assert!(
            matches!(
                &error,
                RenderConfigError::InvalidFeatureSettings {
                    source: FeatureSettingError::InvalidValue { key, .. },
                    ..
                } if key == "mode"
            ),
            "{id}: {error}"
        );
    }
}
