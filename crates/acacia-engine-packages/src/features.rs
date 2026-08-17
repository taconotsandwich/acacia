use std::collections::BTreeSet;

use crate::resolution::ResolvedEnginePackages;
use crate::{catalog, package_spec, BundleArtifact, EnginePackageSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoFeatureContext {
    Runtime,
    Import,
    Scripting,
    ScriptingFfi,
    Editor,
    EditorManifest,
    EditorRuntime,
    EditorShell,
    /// The `acacia` facade crate: the Rust-library distribution surface for
    /// games. Transposes the runtime projection without the C# scripting host.
    Facade,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedCargoFeature {
    pub name: String,
    pub entries: Vec<String>,
}

pub fn runtime_cargo_features_for_package(id: &str) -> &'static [&'static str] {
    cargo_features_for_package(CargoFeatureContext::Runtime, id)
}

pub fn server_runtime_cargo_features_for_package(id: &str) -> &'static [&'static str] {
    package_spec(id)
        .map(|spec| spec.server_runtime_features)
        .unwrap_or(&[])
}

pub fn editor_cargo_features_for_package(id: &str) -> &'static [&'static str] {
    cargo_features_for_package(CargoFeatureContext::EditorShell, id)
}

pub fn cargo_features_for_package(
    context: CargoFeatureContext,
    id: &str,
) -> &'static [&'static str] {
    package_spec(id)
        .map(|spec| match context {
            CargoFeatureContext::Runtime => spec.runtime_features,
            CargoFeatureContext::Import => spec.import_features,
            CargoFeatureContext::Scripting => spec.scripting_features,
            CargoFeatureContext::ScriptingFfi => spec.scripting_ffi_features,
            CargoFeatureContext::Editor => spec.editor_features,
            CargoFeatureContext::EditorManifest => spec.editor_manifest_features,
            CargoFeatureContext::EditorRuntime => spec.editor_runtime_features,
            CargoFeatureContext::EditorShell => spec.editor_shell_features,
            CargoFeatureContext::Facade => spec.facade_features,
        })
        .unwrap_or(&[])
}

pub fn cargo_feature_entries_for_package(
    context: CargoFeatureContext,
    id: &str,
) -> &'static [&'static str] {
    package_spec(id)
        .map(|spec| match context {
            CargoFeatureContext::Runtime => spec.runtime_feature_entries,
            CargoFeatureContext::Import => spec.import_feature_entries,
            CargoFeatureContext::Scripting => spec.scripting_feature_entries,
            CargoFeatureContext::ScriptingFfi => spec.scripting_ffi_feature_entries,
            CargoFeatureContext::Editor => spec.editor_feature_entries,
            CargoFeatureContext::EditorManifest => spec.editor_manifest_feature_entries,
            CargoFeatureContext::EditorRuntime => spec.editor_runtime_feature_entries,
            CargoFeatureContext::EditorShell => spec.editor_shell_feature_entries,
            CargoFeatureContext::Facade => spec.facade_feature_entries,
        })
        .unwrap_or(&[])
}

pub fn generated_cargo_features_for_context(
    context: CargoFeatureContext,
) -> Vec<GeneratedCargoFeature> {
    let mut features = Vec::new();
    for spec in catalog() {
        for feature in cargo_features_for_package(context, spec.id) {
            features.push(GeneratedCargoFeature {
                name: (*feature).to_string(),
                entries: generated_cargo_feature_entries_for_package(context, spec.id),
            });
        }
    }
    features
}

pub fn generated_default_cargo_features_for_context(
    context: CargoFeatureContext,
) -> Option<Vec<String>> {
    match context {
        CargoFeatureContext::Import
        | CargoFeatureContext::Editor
        | CargoFeatureContext::EditorManifest
        | CargoFeatureContext::EditorRuntime
        | CargoFeatureContext::EditorShell => Some(
            generated_cargo_features_for_context(context)
                .into_iter()
                .map(|feature| feature.name)
                .collect(),
        ),
        CargoFeatureContext::Runtime
        | CargoFeatureContext::Scripting
        | CargoFeatureContext::ScriptingFfi
        | CargoFeatureContext::Facade => None,
    }
}

pub fn generated_cargo_feature_entries_for_package(
    context: CargoFeatureContext,
    id: &str,
) -> Vec<String> {
    let Some(spec) = package_spec(id) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for required in package_requires_for_context(spec, context) {
        entries.extend(
            cargo_features_for_package(context, required)
                .iter()
                .map(|feature| (*feature).to_string()),
        );
    }
    entries.extend(
        cargo_feature_entries_for_package(context, spec.id)
            .iter()
            .map(|entry| (*entry).to_string()),
    );
    dedupe_preserving_order(entries)
}

pub(crate) fn package_requires_for_context(
    spec: &EnginePackageSpec,
    context: CargoFeatureContext,
) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Scripting | CargoFeatureContext::ScriptingFfi
            if !spec.managed_feature_inherits_requires =>
        {
            &[]
        }
        _ => spec.requires,
    }
}

fn dedupe_preserving_order(values: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut deduped = Vec::new();
    for value in values {
        if seen.insert(value.clone()) {
            deduped.push(value);
        }
    }
    deduped
}

pub fn editor_cargo_features_for_packages(packages: &ResolvedEnginePackages) -> Vec<String> {
    cargo_features_for_packages(CargoFeatureContext::EditorShell, packages)
}

pub fn bundle_artifacts_for_packages(packages: &ResolvedEnginePackages) -> Vec<BundleArtifact> {
    let mut artifacts = BTreeSet::new();
    for package in packages.enabled() {
        if let Some(spec) = package_spec(package) {
            artifacts.extend(spec.bundle_artifacts.iter().copied());
        }
    }
    artifacts.into_iter().collect()
}

pub fn cargo_features_for_packages(
    context: CargoFeatureContext,
    packages: &ResolvedEnginePackages,
) -> Vec<String> {
    let mut features = BTreeSet::new();
    for package in packages.enabled() {
        for feature in cargo_features_for_package(context, package) {
            features.insert((*feature).to_string());
        }
    }
    features.into_iter().collect()
}

/// The engine packages a build script is compiled for, read from the
/// `CARGO_FEATURE_*` variables Cargo exports for every activated feature.
pub fn packages_enabled_by_cargo_features(context: CargoFeatureContext) -> Vec<&'static str> {
    packages_enabled_by_cargo_features_with(context, |feature| {
        std::env::var_os(cargo_feature_env_var(feature)).is_some()
    })
}

fn packages_enabled_by_cargo_features_with(
    context: CargoFeatureContext,
    activated: impl Fn(&str) -> bool,
) -> Vec<&'static str> {
    catalog()
        .iter()
        .map(|spec| spec.id)
        .filter(|id| {
            let features = cargo_features_for_package(context, id);
            !features.is_empty() && features.iter().all(|feature| activated(feature))
        })
        .collect()
}

fn cargo_feature_env_var(feature: &str) -> String {
    let mut name = String::from("CARGO_FEATURE_");
    name.extend(feature.chars().map(|character| match character {
        '-' => '_',
        other => other.to_ascii_uppercase(),
    }));
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_feature_env_var_matches_the_name_cargo_exports() {
        assert_eq!(
            cargo_feature_env_var("editor-package-acacia-post"),
            "CARGO_FEATURE_EDITOR_PACKAGE_ACACIA_POST"
        );
    }

    #[test]
    fn package_selection_follows_the_activated_cargo_features() {
        assert_eq!(
            packages_enabled_by_cargo_features_with(CargoFeatureContext::EditorShell, |feature| {
                matches!(
                    feature,
                    "editor-package-acacia-rendering" | "editor-package-acacia-post"
                )
            }),
            vec!["acacia-rendering", "acacia-post"]
        );
        assert!(
            packages_enabled_by_cargo_features_with(CargoFeatureContext::EditorShell, |_| false)
                .is_empty()
        );
    }
}
