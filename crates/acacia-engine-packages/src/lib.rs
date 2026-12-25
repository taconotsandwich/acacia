#![forbid(unsafe_code)]

pub mod cargo_workspace;
pub mod feature_sync;
pub mod managed_sources;

mod catalog;
mod compiled;
mod editor_build_plan;
pub mod editor_crate_links;
mod features;
mod managed;
mod manifest;
pub mod package_ffi_links;
mod platform;
mod profiles;
mod resolution;
mod role_asset_types;

pub use catalog::{
    BundleArtifact, DroppedDependencies, EnginePackageDomain, EnginePackageKind, EnginePackageSpec, catalog,
    catalog_hash, engine_packages_read_settings, package_spec, settings_provider_packages,
};
pub use compiled::{UncompiledPackage, emit_compiled_packages, first_uncompiled_package};
pub use editor_build_plan::{EditorBuildPlan, EditorBuildPlanError, resolve_editor_build_plan};
pub use features::{
    CargoFeatureContext, GeneratedCargoFeature, bundle_artifacts_for_packages, cargo_feature_context_for_crate,
    cargo_feature_entries_for_package, cargo_features_for_package, cargo_features_for_packages,
    editor_cargo_features_for_package, editor_cargo_features_for_packages, editor_plugin_name,
    editor_plugins_for_packages, engine_package_runs_in_role, engine_packages_for_role,
    generated_cargo_feature_entries_for_package, generated_cargo_features_for_context,
    generated_default_cargo_features_for_context, packages_enabled_by_cargo_features,
    runtime_cargo_features_for_package, scoped_cargo_features, server_runtime_cargo_features_for_package,
};
pub use managed::{
    is_editor_managed_engine_assembly, managed_build_defines, managed_engine_package_define,
    managed_engine_package_defines,
};
pub use manifest::{
    EDITOR_BUILD_MANIFEST_FILE, EDITOR_BUILD_MANIFEST_SCHEMA, EditorPackageBuildManifest,
    EditorPackageBuildManifestParseError, parse_editor_package_build_manifest,
};
pub use platform::{
    PLATFORM_BUILD_PACKAGE, PLATFORM_BUILD_TARGETS, PlatformBuildTargetSpec, enabled_platform_build_targets,
    host_platform_package_id, platform_build_target, platform_build_targets,
};
pub use profiles::{
    EDITOR_BUILD_PROFILE_DIR, EDITOR_BUILD_PROFILE_SCHEMA, EditorBuildProfile, EditorBuildProfileError,
    ResolvedEditorBuildProfile, editor_build_profile_root, list_bundled_editor_build_profiles,
    list_editor_build_profiles, load_bundled_editor_build_profile, load_editor_build_profile,
    load_named_editor_build_profile, resolve_bundled_editor_build_profile, resolve_custom_editor_build_packages,
    resolve_editor_build_profile, resolve_loaded_editor_build_profile,
};
pub use resolution::{
    EDITOR_CORE_PACKAGE, EnginePackageError, PackageResolutionContext, REQUIRED_ENGINE_PACKAGE, ResolvedEnginePackages,
    resolve_editor_engine_packages, resolve_engine_packages, resolve_engine_packages_for_context,
};
pub use role_asset_types::{NODE_ASSET_TYPE, RoleAssetType, RoleAssetTypes};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
