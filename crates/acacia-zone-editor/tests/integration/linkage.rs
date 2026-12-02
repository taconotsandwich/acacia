//! Crate dependency, catalog ownership, and registry linkage checks.

use acacia_editor::package::{AssetKindClaim, AssetKindProvider, InspectorActionProvider, NewAssetProvider};
use acacia_editor_protocol::EditorRegistry;
use acacia_engine_packages::editor_crate_links::editor_crate_links_source;
use acacia_engine_packages::{
    CargoFeatureContext, EnginePackageKind, editor_plugins_for_packages, package_spec,
    resolve_bundled_editor_build_profile, resolve_engine_packages,
};
use acacia_zone_editor::{PACKAGE, PLUGIN_NAME, register};

#[test]
fn acacia_core_owns_zone_editor_without_a_core_package_feature_and_links_into_hosts() {
    let core = package_spec("acacia-core").expect("acacia-core spec");
    assert_eq!(core.kind, EnginePackageKind::Required);
    assert!(core.crates.contains(&"acacia-zone-editor"));
    assert!(core.editor_crates.contains(&"acacia-zone-editor"));
    assert!(core.editor_runtime_crates.contains(&"acacia-zone-editor"));
    assert!(core.editor_features.is_empty());
    assert!(core.editor_app_features.is_empty());

    let no_extra: [&str; 0] = [];
    let core_only = resolve_engine_packages(no_extra).expect("resolve default required core");
    assert!(core_only.enabled().contains(&"acacia-core".to_string()));
    let resolved_2d = resolve_bundled_editor_build_profile("2d").expect("resolve 2d");
    let resolved_3d = resolve_bundled_editor_build_profile("3d").expect("resolve 3d");
    let resolved_full = resolve_bundled_editor_build_profile("full").expect("resolve full");
    for enabled in [
        core_only.enabled(),
        resolved_2d.packages.enabled(),
        resolved_3d.packages.enabled(),
        resolved_full.packages.enabled(),
    ] {
        let plugins = editor_plugins_for_packages(enabled.iter().map(String::as_str));
        assert!(
            plugins.iter().any(|name| name == PLUGIN_NAME),
            "expected {PLUGIN_NAME} in project editor plugins: {plugins:?}"
        );
    }

    let app_links = editor_crate_links_source(CargoFeatureContext::EditorApp);
    assert!(app_links.contains("acacia_zone_editor::register(_registry);"));
    let cli_links = editor_crate_links_source(CargoFeatureContext::EditorCli);
    assert!(cli_links.contains("acacia_zone_editor::register(_registry);"));
    let play_links = editor_crate_links_source(CargoFeatureContext::PlayChild);
    assert!(play_links.contains("acacia_zone_editor::register(_registry);"));
}

#[test]
fn register_populates_zone_profile_providers_and_stays_core_owned() {
    assert_eq!(PACKAGE, "acacia-core");
    let mut registry = EditorRegistry::default();
    register(&mut registry);

    let asset_kinds = registry.entries::<AssetKindProvider>();
    assert!(asset_kinds.iter().any(|provider| {
        provider.package == PACKAGE
            && matches!(
                provider.claim,
                AssetKindClaim::TypeHeader(claim, _) if claim("acacia.zone.zoneprofile")
            )
    }));

    let new_assets = registry.entries::<NewAssetProvider>();
    assert!(
        new_assets
            .iter()
            .any(|provider| provider.package == PACKAGE && provider.kind == "zone_profile")
    );

    let actions = registry.entries::<InspectorActionProvider>();
    assert!(actions.iter().any(|provider| provider.package == PACKAGE));
}
