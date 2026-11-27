use std::collections::BTreeSet;

use crate::resolution::ResolvedEnginePackages;
use crate::{BundleArtifact, EnginePackageSpec, catalog, package_spec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoFeatureContext {
    Runtime,
    Import,
    Scripting,
    Editor,
    EditorManifest,
    EditorRuntime,
    EditorHost,
    /// acacia-editor-cli: its package features only forward to the editor
    /// and its component manifest.
    EditorCli,
    /// acacia-play-child: its package features forward to the editor runtime
    /// its play backend links.
    PlayChild,
    /// acacia-import-cli: its package features forward to the importer.
    ImportCli,
    /// acacia-build: its package features turn on the package's build-side
    /// crates and forward the package to the importer and the shader baker.
    Build,
    /// acacia-run: its package features forward to the build it runs.
    Run,
    /// acacia-test-runner: its package features forward to the build its
    /// project tests run, and turn on the package's test-side crates.
    TestRunner,
    /// acacia-cli: its package features forward to every host command it
    /// links, and turn on the package's test-side crates.
    Cli,
    /// acacia-shader-aot: its package features turn on the crates whose
    /// shader registries the package bakes.
    ShaderAot,
    /// acacia-editor-shaders: its package features turn on the packages whose
    /// shaders its build script bakes into the editor's shader library.
    EditorShaders,
    EditorApp,
    /// acacia-editor-ui: the authored editor shell follows the package
    /// selection of the editor app that links it.
    EditorUi,
    /// The `acacia` facade crate: the Rust-library distribution surface for
    /// games. Transposes the runtime projection without the C# scripting host.
    Facade,
    /// acacia-acceptance: one feature per package, named by its id, so each
    /// test target builds only the packages it names in `required-features`.
    Acceptance,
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
    cargo_features_for_package(CargoFeatureContext::EditorApp, id)
}

pub fn cargo_features_for_package(
    context: CargoFeatureContext,
    id: &str,
) -> &'static [&'static str] {
    package_spec(id)
        .map(|spec| features_of(context, spec))
        .unwrap_or(&[])
}

/// A package's features in a context's crate.
pub(crate) fn features_of(
    context: CargoFeatureContext,
    spec: &'static EnginePackageSpec,
) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Runtime => spec.runtime_features,
        CargoFeatureContext::Import => spec.import_features,
        CargoFeatureContext::Scripting => spec.scripting_features,
        CargoFeatureContext::Editor => spec.editor_features,
        CargoFeatureContext::EditorManifest => spec.editor_manifest_features,
        CargoFeatureContext::EditorRuntime => spec.editor_runtime_features,
        CargoFeatureContext::EditorHost => spec.editor_host_features,
        CargoFeatureContext::EditorCli => spec.editor_features,
        CargoFeatureContext::PlayChild => spec.editor_runtime_features,
        CargoFeatureContext::ImportCli
        | CargoFeatureContext::Build
        | CargoFeatureContext::Run
        | CargoFeatureContext::TestRunner
        | CargoFeatureContext::Cli
        | CargoFeatureContext::ShaderAot
        | CargoFeatureContext::EditorShaders => spec.import_features,
        CargoFeatureContext::EditorApp => spec.editor_app_features,
        CargoFeatureContext::EditorUi => spec.editor_ui_features,
        CargoFeatureContext::Facade => spec.facade_features,
        CargoFeatureContext::Acceptance => std::slice::from_ref(&spec.id),
    }
}

pub fn cargo_feature_entries_for_package(
    context: CargoFeatureContext,
    id: &str,
) -> &'static [&'static str] {
    package_spec(id)
        .map(|spec| feature_entries_of(context, spec))
        .unwrap_or(&[])
}

fn feature_entries_of(
    context: CargoFeatureContext,
    spec: &EnginePackageSpec,
) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Runtime => spec.runtime_feature_entries,
        CargoFeatureContext::Import => spec.import_feature_entries,
        CargoFeatureContext::Scripting => spec.scripting_feature_entries,
        CargoFeatureContext::Editor => spec.editor_feature_entries,
        CargoFeatureContext::EditorManifest => spec.editor_manifest_feature_entries,
        CargoFeatureContext::EditorRuntime => spec.editor_runtime_feature_entries,
        CargoFeatureContext::EditorHost => spec.editor_host_feature_entries,
        CargoFeatureContext::EditorCli => spec.editor_cli_feature_entries,
        CargoFeatureContext::PlayChild
        | CargoFeatureContext::Run
        | CargoFeatureContext::EditorShaders => &[],
        CargoFeatureContext::ImportCli => spec.import_cli_feature_entries,
        CargoFeatureContext::Build => spec.build_feature_entries,
        CargoFeatureContext::TestRunner => spec.test_runner_feature_entries,
        CargoFeatureContext::Cli => spec.cli_feature_entries,
        CargoFeatureContext::ShaderAot => spec.shader_aot_feature_entries,
        CargoFeatureContext::EditorApp => spec.editor_app_feature_entries,
        CargoFeatureContext::EditorUi => spec.editor_ui_feature_entries,
        CargoFeatureContext::Facade => spec.facade_feature_entries,
        CargoFeatureContext::Acceptance => spec.acceptance_feature_entries,
    }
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
        | CargoFeatureContext::EditorHost
        | CargoFeatureContext::EditorCli
        | CargoFeatureContext::PlayChild
        | CargoFeatureContext::ImportCli
        | CargoFeatureContext::Build
        | CargoFeatureContext::Run
        | CargoFeatureContext::TestRunner
        | CargoFeatureContext::Cli
        | CargoFeatureContext::ShaderAot
        | CargoFeatureContext::EditorShaders
        | CargoFeatureContext::EditorApp
        | CargoFeatureContext::EditorUi
        | CargoFeatureContext::Acceptance => Some(
            default_members_of(context)
                .iter()
                .map(|member| (*member).to_string())
                .chain(
                    generated_cargo_features_for_context(context)
                        .into_iter()
                        .map(|feature| feature.name),
                )
                .collect(),
        ),
        CargoFeatureContext::Runtime
        | CargoFeatureContext::Scripting
        | CargoFeatureContext::Facade => None,
    }
}

pub fn generated_cargo_feature_entries_for_package(
    context: CargoFeatureContext,
    id: &str,
) -> Vec<String> {
    package_spec(id)
        .map(|spec| generated_cargo_feature_entries_for_spec(context, spec))
        .unwrap_or_default()
}

/// The features a context's `default` lists ahead of its packages.
fn default_members_of(context: CargoFeatureContext) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::PlayChild => &["play-backend"],
        CargoFeatureContext::TestRunner => &["build"],
        CargoFeatureContext::Cli => &["build", "run", "test", "lighting"],
        // The crates the GPU scene tests, benches and examples drive beside
        // the baked packages; the baking hosts leave them off.
        CargoFeatureContext::ShaderAot => &["render-tests"],
        CargoFeatureContext::Acceptance => &["harness", "facade"],
        _ => &[],
    }
}

/// A dependency that a context's package features pass each package on to,
/// as that crate's own features for the package.
pub(crate) struct Forward {
    pub(crate) krate: &'static str,
    pub(crate) context: CargoFeatureContext,
    pub(crate) optional: bool,
}

/// The dependencies each context's package features forward to.
pub(crate) fn forwards_of(context: CargoFeatureContext) -> &'static [Forward] {
    match context {
        CargoFeatureContext::EditorApp => &[
            Forward {
                krate: "acacia-editor",
                context: CargoFeatureContext::Editor,
                optional: true,
            },
            Forward {
                krate: "acacia-editor-host",
                context: CargoFeatureContext::EditorHost,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-runtime",
                context: CargoFeatureContext::EditorRuntime,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-ui",
                context: CargoFeatureContext::EditorUi,
                optional: true,
            },
            Forward {
                krate: "acacia-editor-shaders",
                context: CargoFeatureContext::EditorShaders,
                optional: false,
            },
        ],
        CargoFeatureContext::EditorUi => &[
            Forward {
                krate: "acacia-editor",
                context: CargoFeatureContext::Editor,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-host",
                context: CargoFeatureContext::EditorHost,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-shaders",
                context: CargoFeatureContext::EditorShaders,
                optional: false,
            },
        ],
        CargoFeatureContext::EditorCli => &[
            Forward {
                krate: "acacia-editor",
                context: CargoFeatureContext::Editor,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-manifest",
                context: CargoFeatureContext::EditorManifest,
                optional: false,
            },
        ],
        CargoFeatureContext::PlayChild => &[
            Forward {
                krate: "acacia-editor-runtime",
                context: CargoFeatureContext::EditorRuntime,
                optional: true,
            },
            Forward {
                krate: "acacia-editor-shaders",
                context: CargoFeatureContext::EditorShaders,
                optional: true,
            },
        ],
        CargoFeatureContext::ImportCli => &[Forward {
            krate: "acacia-import",
            context: CargoFeatureContext::Import,
            optional: false,
        }],
        CargoFeatureContext::Run => &[Forward {
            krate: "acacia-build",
            context: CargoFeatureContext::Build,
            optional: false,
        }],
        CargoFeatureContext::TestRunner => &[Forward {
            krate: "acacia-build",
            context: CargoFeatureContext::Build,
            optional: true,
        }],
        CargoFeatureContext::Cli => &[
            Forward {
                krate: "acacia-build",
                context: CargoFeatureContext::Build,
                optional: true,
            },
            Forward {
                krate: "acacia-run",
                context: CargoFeatureContext::Run,
                optional: true,
            },
            Forward {
                krate: "acacia-test-runner",
                context: CargoFeatureContext::TestRunner,
                optional: true,
            },
            Forward {
                krate: "acacia-import-cli",
                context: CargoFeatureContext::ImportCli,
                optional: true,
            },
            Forward {
                krate: "acacia-editor-cli",
                context: CargoFeatureContext::EditorCli,
                optional: true,
            },
        ],
        CargoFeatureContext::Build => &[
            Forward {
                krate: "acacia-import",
                context: CargoFeatureContext::Import,
                optional: false,
            },
            Forward {
                krate: "acacia-shader-aot",
                context: CargoFeatureContext::ShaderAot,
                optional: false,
            },
        ],
        // Their renderers draw with the editor's shader library, so a build of
        // either alone, its tests among them, bakes the packages it selects.
        CargoFeatureContext::EditorHost | CargoFeatureContext::EditorRuntime => &[Forward {
            krate: "acacia-editor-shaders",
            context: CargoFeatureContext::EditorShaders,
            optional: false,
        }],
        // Its build script bakes the selected packages' shaders.
        CargoFeatureContext::EditorShaders => &[Forward {
            krate: "acacia-shader-aot",
            context: CargoFeatureContext::ShaderAot,
            optional: false,
        }],
        CargoFeatureContext::Acceptance => &[
            Forward {
                krate: "acacia-editor-runtime",
                context: CargoFeatureContext::EditorRuntime,
                optional: true,
            },
            Forward {
                krate: "acacia-import",
                context: CargoFeatureContext::Import,
                optional: true,
            },
            Forward {
                krate: "acacia",
                context: CargoFeatureContext::Facade,
                optional: true,
            },
            Forward {
                krate: "acacia-editor-shaders",
                context: CargoFeatureContext::EditorShaders,
                optional: true,
            },
        ],
        _ => &[],
    }
}

/// A package's generated feature entries: its required packages' features,
/// its features in the crates its context forwards to, its own entries, and
/// in the editor app, its editor crates.
pub(crate) fn generated_cargo_feature_entries_for_spec(
    context: CargoFeatureContext,
    spec: &EnginePackageSpec,
) -> Vec<String> {
    let mut entries = Vec::new();
    for required in package_requires_for_context(spec, context) {
        entries.extend(
            cargo_features_for_package(context, required)
                .iter()
                .map(|feature| (*feature).to_string()),
        );
    }
    for forward in forwards_of(context) {
        let marker = if forward.optional { "?" } else { "" };
        entries.extend(
            cargo_features_for_package(forward.context, spec.id)
                .iter()
                .map(|feature| format!("{}{marker}/{feature}", forward.krate)),
        );
    }
    entries.extend(
        feature_entries_of(context, spec)
            .iter()
            .map(|entry| (*entry).to_string()),
    );
    if context == CargoFeatureContext::EditorApp {
        entries.extend(
            spec.editor_crates
                .iter()
                .map(|editor_crate| format!("dep:{editor_crate}")),
        );
    }
    if context == CargoFeatureContext::PlayChild {
        for runtime_crate in spec.editor_runtime_crates {
            entries.push(format!("dep:{runtime_crate}"));
            entries.push(format!("{runtime_crate}/runtime"));
        }
    }
    dedupe_preserving_order(entries)
}

/// The plugin name a crate's editor extensions are declared under: its crate
/// name as Rust spells it.
pub fn editor_plugin_name(editor_crate: &str) -> String {
    editor_crate.replace('-', "_")
}

/// The editor plugins of `packages`' editor crates, for the editor to run
/// for a project that enables them.
pub fn editor_plugins_for_packages<'a>(
    packages: impl IntoIterator<Item = &'a str>,
) -> BTreeSet<String> {
    packages
        .into_iter()
        .filter_map(package_spec)
        .flat_map(|spec| spec.editor_crates.iter())
        .map(|editor_crate| editor_plugin_name(editor_crate))
        .collect()
}

pub(crate) fn package_requires_for_context(
    spec: &EnginePackageSpec,
    context: CargoFeatureContext,
) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Scripting if !spec.managed_feature_inherits_requires => &[],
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
    cargo_features_for_packages(CargoFeatureContext::EditorApp, packages)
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
#[path = "tests/features/mod.rs"]
mod tests;
