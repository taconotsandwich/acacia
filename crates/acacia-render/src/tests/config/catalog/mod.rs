use super::*;

/// The canonical native-backed feature set the build-time compiler resolves,
/// as `(managed authored type, engine feature id)` pairs. The managed side
/// asserts the identical set from the other direction (its concrete feature
/// classes and their `IsNativeBacked` flags) in the C# test
/// `AcaciaRendererFeatureAssets_ExposeBuiltInFeatureIds`
/// (dotnet/Acacia/Engine/Tests/ProjectSettingsTests.RendererFeatures.cs).
/// Adding a native feature means updating both sides; whichever drifts fails.
const CANONICAL: &[(&str, &str)] = &[
    ("AcaciaShadowFeature", "acacia::shadow_csm"),
    (
        "AcaciaForwardPlusLightingFeature",
        "acacia::forward_plus_lighting",
    ),
    ("AcaciaGBufferFeature", "acacia::gbuffer"),
    ("AcaciaDepthCopyFeature", "acacia::depth_copy"),
    ("AcaciaDecalFeature", "acacia::decals"),
    ("AcaciaSsaoFeature", "acacia::ssao"),
    ("AcaciaDeferredLightingFeature", "acacia::deferred_lighting"),
    ("AcaciaOpaqueFeature", "acacia::opaque_unlit"),
    ("AcaciaSkyFeature", "acacia::sky"),
    ("AcaciaTransparentFeature", "acacia::transparent"),
    ("AcaciaDepthOfFieldFeature", "acacia::depth_of_field"),
    ("AcaciaBloomFeature", "acacia::bloom"),
    ("AcaciaColorGradingFeature", "acacia::color_grading"),
    ("AcaciaTonemapFeature", "acacia::tonemap"),
    ("AcaciaAntiAliasingFeature", "acacia::anti_aliasing"),
    ("AcaciaRenderFeature2D", "acacia::render2d"),
    ("AcaciaUiWorldSpaceFeature", "acacia::ui_world_space"),
    ("AcaciaUiScreenCameraFeature", "acacia::ui_screen_camera"),
    ("AcaciaUiOverlayFeature", "acacia::ui_overlay"),
    ("AcaciaCompositeFeature", "acacia::composite"),
    ("AcaciaIndirectDrawFeature", "acacia::indirect_draw"),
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
    assert_eq!(
        types.len(),
        type_count,
        "duplicate authored type in catalog"
    );
    assert_eq!(ids.len(), id_count, "duplicate feature id in catalog");
}

#[test]
fn every_descriptor_normalizes_default_settings() {
    // Each catalog entry the compiler may encounter must yield valid default
    // settings from an empty authored source, so an authored feature with no
    // overrides bakes cleanly.
    for feature in FEATURES {
        normalize_feature_settings(feature, &Table::new()).unwrap_or_else(|error| {
            panic!(
                "{} failed to normalize defaults: {error}",
                feature.authored_type
            )
        });
    }
}

#[test]
fn lookup_resolves_fully_qualified_managed_type() {
    let descriptor = authored_feature_descriptor("Acacia.Engine.AcaciaGBufferFeature")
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
    assert_eq!(
        authored_feature_required_package("acacia::render2d"),
        Some(PKG_RENDER2D)
    );
    assert_eq!(
        authored_feature_required_package("acacia::ui_overlay"),
        Some(PKG_UI)
    );
    assert_eq!(
        authored_feature_required_package("acacia::composite"),
        Some(PKG_POST)
    );
    assert_eq!(
        authored_feature_required_package("acacia::bloom"),
        Some(PKG_POST)
    );
    assert_eq!(
        authored_feature_required_package("acacia::ssao"),
        Some(PKG_RENDER3D)
    );
    assert_eq!(authored_feature_required_package("acacia::unknown"), None);
}

/// The depth-of-field blur is held to a tenth of the view height, past which
/// its gather grows too sparse to cover the disc.
#[test]
fn depth_of_field_holds_its_blur_radius_in_range() {
    let descriptor = authored_feature_descriptor("AcaciaDepthOfFieldFeature")
        .expect("depth of field is in the catalog");
    let defaults = normalize_feature_settings(descriptor, &Table::new()).unwrap();
    assert_eq!(
        defaults.get("max_blur_radius").and_then(Value::as_float),
        Some(f64::from(0.015f32))
    );
    let mut source = Table::new();
    source.insert("max_blur_radius".to_string(), Value::Float(0.2));
    assert!(normalize_feature_settings(descriptor, &source).is_err());
}

/// Exposure belongs to the camera. The tone mapper has no exposure of its
/// own, so an authored tonemap feature that still sets one is rejected
/// instead of silently scaling the image a second time.
#[test]
fn tonemap_rejects_an_authored_exposure() {
    let descriptor =
        authored_feature_descriptor("AcaciaTonemapFeature").expect("tonemap is in the catalog");
    let mut source = Table::new();
    source.insert("exposure".to_string(), Value::Float(1.25));

    let error = normalize_feature_settings(descriptor, &source)
        .expect_err("exposure is not a tonemap setting");

    assert_eq!(
        error,
        "AcaciaTonemapFeature has unknown setting \"exposure\""
    );
}
