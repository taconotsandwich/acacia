pub mod feature_sync;

mod catalog;
mod editor_build_plan;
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
    editor_cargo_features_for_packages, generated_cargo_feature_entries_for_package,
    generated_cargo_features_for_context, generated_default_cargo_features_for_context,
    runtime_cargo_features_for_package, server_runtime_cargo_features_for_package,
    CargoFeatureContext, GeneratedCargoFeature,
};
pub use managed::{managed_engine_package_define, managed_engine_package_defines};
pub use manifest::{
    editor_package_manifest_candidates_from_executable, EditorPackageBuildManifest,
    EDITOR_BUILD_MANIFEST_FILE, EDITOR_BUILD_MANIFEST_SCHEMA,
};
pub use platform::{
    enabled_platform_build_targets, host_platform_package_id, platform_build_target,
    platform_build_targets, PlatformBuildTargetSpec, PLATFORM_BUILD_PACKAGE,
    PLATFORM_BUILD_TARGETS,
};
pub use profiles::{
    bundled_template_presets, default_template_id, editor_build_profile_root,
    list_bundled_editor_build_profiles, list_editor_build_profiles,
    load_bundled_editor_build_profile, load_editor_build_profile, load_named_editor_build_profile,
    resolve_bundled_editor_build_profile, resolve_custom_editor_build_packages,
    resolve_editor_build_profile, resolve_loaded_editor_build_profile, template_project_packages,
    EditorBuildProfile, EditorBuildProfileError, EditorBuildProfileTemplate,
    ResolvedEditorBuildProfile, TemplatePreset, EDITOR_BUILD_PROFILE_DIR,
    EDITOR_BUILD_PROFILE_SCHEMA,
};
pub use resolution::{
    resolve_editor_engine_packages, resolve_engine_packages, resolve_engine_packages_for_context,
    EnginePackageError, PackageResolutionContext, ResolvedEnginePackages, EDITOR_CORE_PACKAGE,
    REQUIRED_ENGINE_PACKAGE,
};

#[cfg(test)]
mod tests;
