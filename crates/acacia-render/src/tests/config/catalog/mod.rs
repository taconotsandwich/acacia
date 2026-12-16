use super::*;

/// The canonical native-backed feature set the build-time compiler resolves,
/// as `(managed authored type, engine feature id)` pairs. The managed side
/// asserts the identical set from the other direction (its concrete feature
/// classes and their `IsNativeBacked` flags) in the C# test
/// `AcaciaRenderFeatureAssets_ExposeBuiltInFeatureIds`
/// (dotnet/Acacia/Engine/Tests/ProjectSettingsTests.RendererFeatures.cs).
/// Adding a native feature means updating both sides; whichever drifts fails.
const CANONICAL: &[(&str, &str)] = &[
    ("AcaciaShadowFeatureAsset", "acacia::shadow"),
    ("AcaciaLightClustersFeatureAsset", "acacia::light_clusters"),
    ("AcaciaGBufferFeatureAsset", "acacia::gbuffer"),
    ("AcaciaDepthCopyFeatureAsset", "acacia::depth_copy"),
    ("AcaciaDecalFeatureAsset", "acacia::decal"),
    ("AcaciaSsaoFeatureAsset", "acacia::ssao"),
    ("AcaciaVolumetricFeatureAsset", "acacia::volumetric"),
    ("AcaciaContactShadowFeatureAsset", "acacia::contact_shadow"),
    ("AcaciaDeferredLightingFeatureAsset", "acacia::deferred_lighting"),
    ("AcaciaSubsurfaceFeatureAsset", "acacia::subsurface"),
    ("AcaciaOpaqueFeatureAsset", "acacia::opaque"),
    ("AcaciaSkyFeatureAsset", "acacia::sky"),
    ("AcaciaTransparentFeatureAsset", "acacia::transparent"),
    ("AcaciaDepthOfFieldFeatureAsset", "acacia::depth_of_field"),
    ("AcaciaMotionBlurFeatureAsset", "acacia::motion_blur"),
    (
        "AcaciaTemporalAntiAliasingFeatureAsset",
        "acacia::temporal_anti_aliasing",
    ),
    ("AcaciaBloomFeatureAsset", "acacia::bloom"),
    ("AcaciaColorGradingFeatureAsset", "acacia::color_grading"),
    ("AcaciaTonemapFeatureAsset", "acacia::tonemap"),
    ("AcaciaAntiAliasingFeatureAsset", "acacia::anti_aliasing"),
    ("AcaciaSpritesFeatureAsset", "acacia::sprites"),
    ("AcaciaWorldSpritesFeatureAsset", "acacia::world_sprites"),
    ("AcaciaUIWorldSpaceFeatureAsset", "acacia::ui_world_space"),
    ("AcaciaUIScreenCameraFeatureAsset", "acacia::ui_screen_camera"),
    ("AcaciaUIOverlayFeatureAsset", "acacia::ui_overlay"),
    ("AcaciaCompositeFeatureAsset", "acacia::composite"),
    ("AcaciaIndirectDrawFeatureAsset", "acacia::indirect_draw"),
];

fn sorted<T: Clone + Ord>(mut values: Vec<T>) -> Vec<T> {
    values.sort();
    values
}

#[test]
fn catalog_matches_canonical_native_backed_set() {
    let actual = sorted(
        FEATURES
            .iter()
            .map(|feature| (feature.authored_type, feature.feature_id))
            .collect(),
    );
    let expected = sorted(CANONICAL.to_vec());
    assert_eq!(actual, expected);
}

#[test]
fn catalog_entries_are_unique() {
    let mut types = sorted(FEATURES.iter().map(|f| f.authored_type).collect());
    let mut ids = sorted(FEATURES.iter().map(|f| f.feature_id).collect());
    let type_count = types.len();
    let id_count = ids.len();
    types.dedup();
    ids.dedup();
    assert_eq!(types.len(), type_count, "duplicate authored type in catalog");
    assert_eq!(ids.len(), id_count, "duplicate feature id in catalog");
}

#[test]
fn every_descriptor_normalizes_default_settings() {
    // Each catalog entry the compiler may encounter must yield valid default
    // settings from an empty authored source, so an authored feature with no
    // overrides bakes cleanly.
    for feature in FEATURES {
        normalize_feature_settings(feature, &Table::new())
            .unwrap_or_else(|error| panic!("{} failed to normalize defaults: {error}", feature.authored_type));
    }
}

#[test]
fn lookup_resolves_fully_qualified_managed_type() {
    let descriptor = authored_feature_descriptor("Acacia.Engine.AcaciaGBufferFeatureAsset")
        .expect("fully qualified managed type resolves");
    assert_eq!(descriptor.feature_id, "acacia::gbuffer");
}

#[test]
fn every_feature_maps_to_a_known_implementing_package() {
    // Build-time validation relies on every catalog feature naming exactly
    // one of the four engine packages that implement render features. A new
    // feature backed by some other package must extend this set deliberately.
    for feature in FEATURES {
        assert!(
            matches!(
                feature.required_package,
                PKG_POST | PKG_RENDER2D | PKG_RENDER3D | PKG_UI
            ),
            "{} names unknown implementing package {}",
            feature.authored_type,
            feature.required_package
        );
        assert_eq!(
            authored_feature_required_package(feature.feature_id),
            Some(feature.required_package),
            "lookup disagrees with catalog for {}",
            feature.feature_id
        );
    }
}

#[test]
fn required_package_pins_representative_features() {
    // Spot-check the mapping's load-bearing cases: the 2D renderer feature is
    // implemented by the 2D package, UI features by the UI package, the shared
    // post effects by the dimension-neutral post package, and the 3D-only
    // effects by the 3D package.
    assert_eq!(authored_feature_required_package("acacia::sprites"), Some(PKG_RENDER2D));
    assert_eq!(
        authored_feature_required_package("acacia::world_sprites"),
        Some(PKG_RENDER2D)
    );
    assert_eq!(authored_feature_required_package("acacia::ui_overlay"), Some(PKG_UI));
    assert_eq!(authored_feature_required_package("acacia::composite"), Some(PKG_POST));
    assert_eq!(authored_feature_required_package("acacia::bloom"), Some(PKG_POST));
    assert_eq!(authored_feature_required_package("acacia::ssao"), Some(PKG_RENDER3D));
    assert_eq!(authored_feature_required_package("acacia::unknown"), None);
}

#[test]
fn sky_feature_refuses_the_cubemap_the_scene_now_authors() {
    // SkyCubemap carries the cubemap sky's faces and luminance, so a
    // skybox feature asset that still names them is refused rather than
    // silently drawing nothing.
    let descriptor = authored_feature_descriptor("AcaciaSkyFeatureAsset").expect("skybox is a catalog feature");
    let mut source = Table::new();
    for key in ["face_px", "face_nx", "face_py", "face_ny", "face_pz", "face_nz"] {
        source.insert(
            key.to_string(),
            Value::String(format!("project://assets/sky/{key}.png")),
        );
    }
    source.insert("intensity".to_string(), Value::Float(1.5));

    let error =
        normalize_feature_settings(descriptor, &source).expect_err("a skybox feature naming cubemap faces is stale");
    assert!(
        matches!(
            error,
            crate::config::FeatureSettingsError::UnknownSetting {
                authored_type: "AcaciaSkyFeatureAsset",
                ..
            }
        ),
        "{error}"
    );
    let settings =
        normalize_feature_settings(descriptor, &Table::new()).expect("default sky quality settings normalize");
    for key in [
        "face_px",
        "face_nx",
        "face_py",
        "face_ny",
        "face_pz",
        "face_nz",
        "intensity",
        "luminance",
        "rotation",
    ] {
        assert!(
            !settings.contains_key(key),
            "sky feature settings must not contain scene content {key}"
        );
    }
}

#[test]
fn sky_feature_authors_only_validated_quality_settings() {
    let descriptor =
        authored_feature_descriptor("AcaciaSkyFeatureAsset").expect("scene sky capability uses the sky feature");
    assert_eq!(descriptor.feature_id, "acacia::sky");
    let defaults = normalize_feature_settings(descriptor, &Table::new()).unwrap();
    assert_eq!(defaults.get("aerial_slices"), Some(&acacia_binary::Value::Integer(32)));
    assert_eq!(
        defaults.get("environment_update"),
        Some(&acacia_binary::Value::Integer(0))
    );
    assert_eq!(defaults.get("clouds_quality"), Some(&acacia_binary::Value::Integer(0)));
    for (key, value) in [
        ("aerial_slices", 0),
        ("aerial_slices", 129),
        ("environment_update", 2),
        ("clouds_quality", 4),
    ] {
        let mut source = Table::new();
        source.insert(key.into(), acacia_binary::Value::Integer(value));
        assert!(
            normalize_feature_settings(descriptor, &source).is_err(),
            "accepted {key}={value}"
        );
    }
    let mut content = Table::new();
    content.insert("luminance".into(), acacia_binary::Value::Float(2.0));
    assert!(normalize_feature_settings(descriptor, &content).is_err());
}

/// The depth-of-field blur is held to a tenth of the view height, past which
/// its gather grows too sparse to cover the disc.
#[test]
fn depth_of_field_holds_its_blur_radius_in_range() {
    let descriptor =
        authored_feature_descriptor("AcaciaDepthOfFieldFeatureAsset").expect("depth of field is in the catalog");
    let defaults = normalize_feature_settings(descriptor, &Table::new()).unwrap();
    assert_eq!(
        defaults.get("max_blur_radius").and_then(Value::as_float),
        Some(f64::from(0.015f32))
    );
    let mut source = Table::new();
    source.insert("max_blur_radius".to_string(), Value::Float(0.2));
    assert!(normalize_feature_settings(descriptor, &source).is_err());
}

/// Temporal anti-aliasing holds each authored setting to the range its
/// resolve works in, and its quality to the three it has.
#[test]
fn temporal_aa_holds_its_settings_in_range() {
    let descriptor = authored_feature_descriptor("AcaciaTemporalAntiAliasingFeatureAsset")
        .expect("temporal anti-aliasing is in the catalog");
    let defaults = normalize_feature_settings(descriptor, &Table::new()).unwrap();
    assert_eq!(defaults.get("quality").and_then(Value::as_integer), Some(1));
    for (key, value) in [
        ("sharpness", 0.0f32),
        ("current_frame_weight", 0.1),
        ("anti_flicker", 0.5),
    ] {
        assert_eq!(
            defaults.get(key).and_then(Value::as_float),
            Some(f64::from(value)),
            "{key}"
        );
    }
    for (key, value) in [
        ("quality", Value::Integer(3)),
        ("sharpness", Value::Float(1.5)),
        ("current_frame_weight", Value::Float(0.0)),
        ("anti_flicker", Value::Float(-0.1)),
    ] {
        let mut source = Table::new();
        source.insert(key.to_string(), value);
        assert!(normalize_feature_settings(descriptor, &source).is_err(), "{key}");
    }
}

/// Exposure belongs to the camera. The tone mapper has no exposure of its
/// own, so an authored tonemap feature that still sets one is rejected
/// instead of silently scaling the image a second time.
#[test]
fn tonemap_rejects_an_authored_exposure() {
    let descriptor = authored_feature_descriptor("AcaciaTonemapFeatureAsset").expect("tonemap is in the catalog");
    let mut source = Table::new();
    source.insert("exposure".to_string(), Value::Float(1.25));

    let error = normalize_feature_settings(descriptor, &source).expect_err("exposure is not a tonemap setting");

    assert_eq!(
        error,
        crate::config::FeatureSettingsError::UnknownSetting {
            authored_type: "AcaciaTonemapFeatureAsset",
            key: "exposure".to_owned(),
        }
    );
    assert_eq!(
        error.to_string(),
        "AcaciaTonemapFeatureAsset has unknown setting \"exposure\""
    );
}

#[test]
fn motion_blur_bounds_its_amount_radius_and_reconstruction_work() {
    let descriptor = authored_feature_descriptor("AcaciaMotionBlurFeatureAsset").unwrap();
    let defaults = normalize_feature_settings(descriptor, &Table::new()).unwrap();
    assert_eq!(defaults.get("amount").and_then(Value::as_float), Some(0.5));
    assert_eq!(defaults.get("sample_count").and_then(Value::as_integer), Some(16));
    for (key, value) in [
        ("amount", Value::Float(-0.1)),
        ("amount", Value::Float(1.1)),
        ("max_blur_radius", Value::Float(0.2)),
        ("sample_count", Value::Integer(3)),
        ("sample_count", Value::Integer(65)),
    ] {
        let mut source = Table::new();
        source.insert(key.to_owned(), value);
        assert!(normalize_feature_settings(descriptor, &source).is_err(), "{key}");
    }
}

#[test]
fn contact_rays_normalize_and_reject_invalid_settings() {
    let descriptor = authored_feature_descriptor("AcaciaContactShadowFeatureAsset").unwrap();
    let defaults = normalize_feature_settings(descriptor, &Table::new()).unwrap();
    assert_eq!(defaults["steps"].as_integer(), Some(16));
    assert_eq!(defaults["half_resolution"].as_bool(), Some(true));
    for (key, value) in [
        ("length", Value::Float(-1.0)),
        ("max_distance", Value::Float(f64::INFINITY)),
        ("thickness", Value::Float(-0.1)),
        ("steps", Value::Integer(0)),
        ("steps", Value::Integer(65)),
    ] {
        let settings = [(key.into(), value)].into_iter().collect();
        assert!(normalize_feature_settings(descriptor, &settings).is_err(), "{key}");
    }
}
