pub mod feature_sync;
pub mod managed_sources;

mod catalog;
mod editor_build_plan;
pub mod editor_crate_links;
mod features;
mod managed;
mod manifest;
mod platform;
mod profiles;
mod resolution;

pub use catalog::{
    catalog, catalog_hash, package_spec, BundleArtifact, EnginePackageDomain, EnginePackageKind,
    EnginePackageSpec,
};
pub use editor_build_plan::{resolve_editor_build_plan, EditorBuildPlan};
pub use features::{
    bundle_artifacts_for_packages, cargo_feature_entries_for_package, cargo_features_for_package,
    cargo_features_for_packages, editor_cargo_features_for_package,
    editor_cargo_features_for_packages, editor_plugin_name, editor_plugins_for_packages,
    generated_cargo_feature_entries_for_package, generated_cargo_features_for_context,
    generated_default_cargo_features_for_context, packages_enabled_by_cargo_features,
    runtime_cargo_features_for_package, server_runtime_cargo_features_for_package,
    CargoFeatureContext, GeneratedCargoFeature,
};
pub use managed::{
    is_editor_managed_engine_assembly, managed_engine_package_define,
    managed_engine_package_defines,
};
pub use manifest::{
    parse_editor_package_build_manifest_v1, EditorPackageBuildManifest,
    EditorPackageBuildManifestV1ParseError, EDITOR_BUILD_MANIFEST_FILE,
    EDITOR_BUILD_MANIFEST_SCHEMA_V1,
};
pub use platform::{
    enabled_platform_build_targets, host_platform_package_id, platform_build_target,
    platform_build_targets, PlatformBuildTargetSpec, PLATFORM_BUILD_PACKAGE,
    PLATFORM_BUILD_TARGETS,
};
pub use profiles::{
    editor_build_profile_root, list_bundled_editor_build_profiles, list_editor_build_profiles,
    load_bundled_editor_build_profile, load_editor_build_profile, load_named_editor_build_profile,
    resolve_bundled_editor_build_profile, resolve_custom_editor_build_packages,
    resolve_editor_build_profile, resolve_loaded_editor_build_profile, EditorBuildProfile,
    EditorBuildProfileError, ResolvedEditorBuildProfile, EDITOR_BUILD_PROFILE_DIR,
    EDITOR_BUILD_PROFILE_SCHEMA_V1,
};
pub use resolution::{
    resolve_editor_engine_packages, resolve_engine_packages, resolve_engine_packages_for_context,
    EnginePackageError, PackageResolutionContext, ResolvedEnginePackages, EDITOR_CORE_PACKAGE,
    REQUIRED_ENGINE_PACKAGE,
};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
