use std::collections::BTreeSet;

use crate::resolution::{EDITOR_CORE_PACKAGE, ResolvedEnginePackages};
use crate::{BundleArtifact, EnginePackageKind, EnginePackageSpec, catalog, package_spec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoFeatureContext {
    Runtime,
    Import,
    Scripting,
    EditorManifest,
    /// acacia-editor-cli: its package features forward to the component
    /// manifest, the importer, and the editor shader library its headless
    /// editor session links.
    EditorCli,
    /// acacia-play-child: its package features forward to the runtime, the
    /// editor manifest and the shader library its play backend links, and turn
    /// on the package's editor runtime crates.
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
    /// acacia-editor-shaders: its package features turn on the packages whose
    /// shaders its build script bakes into the editor's shader library.
    EditorShaders,
    EditorApp,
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
    package_spec(id).map(|spec| spec.server_runtime_features).unwrap_or(&[])
}

pub fn editor_cargo_features_for_package(id: &str) -> &'static [&'static str] {
    cargo_features_for_package(CargoFeatureContext::EditorApp, id)
}

pub fn cargo_features_for_package(context: CargoFeatureContext, id: &str) -> &'static [&'static str] {
    package_spec(id).map(|spec| features_of(context, spec)).unwrap_or(&[])
}

/// The host context whose manifest belongs to Cargo package `crate_name`, if any.
pub fn cargo_feature_context_for_crate(crate_name: &str) -> Option<CargoFeatureContext> {
    match crate_name {
        "acacia-runtime" => Some(CargoFeatureContext::Runtime),
        "acacia-import" => Some(CargoFeatureContext::Import),
        "acacia-script-cs" => Some(CargoFeatureContext::Scripting),
        "acacia-editor-manifest" => Some(CargoFeatureContext::EditorManifest),
        "acacia-editor-cli" => Some(CargoFeatureContext::EditorCli),
        "acacia-play-child" => Some(CargoFeatureContext::PlayChild),
        "acacia-import-cli" => Some(CargoFeatureContext::ImportCli),
        "acacia-build" => Some(CargoFeatureContext::Build),
        "acacia-run" => Some(CargoFeatureContext::Run),
        "acacia-test-runner" => Some(CargoFeatureContext::TestRunner),
        "acacia-cli" => Some(CargoFeatureContext::Cli),
        "acacia-editor-shaders" => Some(CargoFeatureContext::EditorShaders),
        "acacia-editor-app" => Some(CargoFeatureContext::EditorApp),
        "acacia" => Some(CargoFeatureContext::Facade),
        "acacia-acceptance" => Some(CargoFeatureContext::Acceptance),
        _ => None,
    }
}

/// A package's features in a context's crate.
pub(crate) fn features_of(context: CargoFeatureContext, spec: &'static EnginePackageSpec) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Runtime => spec.runtime_features,
        CargoFeatureContext::Import => spec.import_features,
        CargoFeatureContext::Scripting => spec.scripting_features,
        CargoFeatureContext::EditorManifest => spec.editor_manifest_features,
        CargoFeatureContext::EditorCli => spec.editor_features,
        CargoFeatureContext::PlayChild => spec.editor_runtime_features,
        CargoFeatureContext::ImportCli
        | CargoFeatureContext::Build
        | CargoFeatureContext::Run
        | CargoFeatureContext::TestRunner
        | CargoFeatureContext::Cli
        | CargoFeatureContext::EditorShaders => spec.import_features,
        CargoFeatureContext::EditorApp => spec.editor_app_features,
        CargoFeatureContext::Facade => spec.facade_features,
        CargoFeatureContext::Acceptance => std::slice::from_ref(&spec.id),
    }
}

pub fn cargo_feature_entries_for_package(context: CargoFeatureContext, id: &str) -> &'static [&'static str] {
    package_spec(id)
        .map(|spec| feature_entries_of(context, spec))
        .unwrap_or(&[])
}

fn feature_entries_of(context: CargoFeatureContext, spec: &EnginePackageSpec) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Runtime => spec.runtime_feature_entries,
        CargoFeatureContext::Import => spec.import_feature_entries,
        CargoFeatureContext::Scripting => spec.scripting_feature_entries,
        CargoFeatureContext::EditorManifest => spec.editor_manifest_feature_entries,
        CargoFeatureContext::EditorCli => spec.editor_cli_feature_entries,
        CargoFeatureContext::PlayChild => spec.editor_runtime_feature_entries,
        CargoFeatureContext::Run | CargoFeatureContext::EditorShaders => &[],
        CargoFeatureContext::ImportCli => spec.import_cli_feature_entries,
        CargoFeatureContext::Build => spec.build_feature_entries,
        CargoFeatureContext::TestRunner => spec.test_runner_feature_entries,
        CargoFeatureContext::Cli => spec.cli_feature_entries,
        CargoFeatureContext::EditorApp => spec.editor_app_feature_entries,
        CargoFeatureContext::Facade => spec.facade_feature_entries,
        CargoFeatureContext::Acceptance => spec.acceptance_feature_entries,
    }
}

pub fn generated_cargo_features_for_context(context: CargoFeatureContext) -> Vec<GeneratedCargoFeature> {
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

pub fn generated_default_cargo_features_for_context(context: CargoFeatureContext) -> Option<Vec<String>> {
    match context {
        CargoFeatureContext::Import
        | CargoFeatureContext::EditorManifest
        | CargoFeatureContext::EditorCli
        | CargoFeatureContext::PlayChild
        | CargoFeatureContext::ImportCli
        | CargoFeatureContext::Build
        | CargoFeatureContext::Run
        | CargoFeatureContext::TestRunner
        | CargoFeatureContext::Cli
        | CargoFeatureContext::EditorShaders
        | CargoFeatureContext::EditorApp
        | CargoFeatureContext::Acceptance => Some(
            base_members_of(context)
                .iter()
                .map(|member| member.name.to_string())
                .chain(
                    generated_cargo_features_for_context(context)
                        .into_iter()
                        .map(|feature| feature.name),
                )
                .collect(),
        ),
        CargoFeatureContext::Runtime | CargoFeatureContext::Scripting | CargoFeatureContext::Facade => None,
    }
}

pub fn generated_cargo_feature_entries_for_package(context: CargoFeatureContext, id: &str) -> Vec<String> {
    package_spec(id)
        .map(|spec| generated_cargo_feature_entries_for_spec(context, spec))
        .unwrap_or_default()
}

struct BaseMember {
    name: &'static str,
    required_packages: &'static [&'static str],
}

fn base_members_of(context: CargoFeatureContext) -> &'static [BaseMember] {
    match context {
        CargoFeatureContext::EditorManifest => &[
            BaseMember {
                name: "input-authoring",
                required_packages: &["acacia-input"],
            },
            BaseMember {
                name: "node-references",
                required_packages: &[],
            },
        ],
        CargoFeatureContext::PlayChild => &[
            BaseMember {
                name: "play-backend",
                required_packages: &[],
            },
            BaseMember {
                name: "gamepad",
                required_packages: &[],
            },
            BaseMember {
                name: "input-maps",
                required_packages: &[],
            },
            BaseMember {
                name: "node-references",
                required_packages: &[],
            },
        ],
        CargoFeatureContext::TestRunner => &[BaseMember {
            name: "build",
            required_packages: &[],
        }],
        CargoFeatureContext::Cli => &[
            BaseMember {
                name: "build",
                required_packages: &[],
            },
            BaseMember {
                name: "run",
                required_packages: &[],
            },
            BaseMember {
                name: "test",
                required_packages: &[],
            },
            BaseMember {
                name: "lighting",
                required_packages: &["acacia-rendering3d"],
            },
        ],
        CargoFeatureContext::Acceptance => &[
            BaseMember {
                name: "harness",
                required_packages: &[],
            },
            BaseMember {
                name: "facade",
                required_packages: &[],
            },
        ],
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
                krate: "acacia-runtime",
                context: CargoFeatureContext::Runtime,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-manifest",
                context: CargoFeatureContext::EditorManifest,
                optional: false,
            },
            Forward {
                krate: "acacia-import",
                context: CargoFeatureContext::Import,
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
                krate: "acacia-editor-manifest",
                context: CargoFeatureContext::EditorManifest,
                optional: false,
            },
            Forward {
                krate: "acacia-import",
                context: CargoFeatureContext::Import,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-shaders",
                context: CargoFeatureContext::EditorShaders,
                optional: false,
            },
        ],
        CargoFeatureContext::PlayChild => &[
            Forward {
                krate: "acacia-runtime",
                context: CargoFeatureContext::Runtime,
                optional: true,
            },
            Forward {
                krate: "acacia-editor-manifest",
                context: CargoFeatureContext::EditorManifest,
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
        CargoFeatureContext::Build => &[Forward {
            krate: "acacia-import",
            context: CargoFeatureContext::Import,
            optional: false,
        }],
        CargoFeatureContext::EditorShaders => &[],
        CargoFeatureContext::Acceptance => &[
            Forward {
                krate: "acacia-runtime",
                context: CargoFeatureContext::Runtime,
                optional: false,
            },
            Forward {
                krate: "acacia-editor-manifest",
                context: CargoFeatureContext::EditorManifest,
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
    generated_cargo_feature_entries_for_spec_in(context, spec, catalog())
}

pub(crate) fn generated_cargo_feature_entries_for_spec_in(
    context: CargoFeatureContext,
    spec: &EnginePackageSpec,
    specs: &[EnginePackageSpec],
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
    if !(spec.kind == EnginePackageKind::Required && context == CargoFeatureContext::Acceptance) {
        entries.extend(
            feature_entries_of(context, spec)
                .iter()
                .map(|entry| (*entry).to_string()),
        );
    }
    if matches!(
        context,
        CargoFeatureContext::Build | CargoFeatureContext::EditorShaders | CargoFeatureContext::Acceptance
    ) {
        entries.extend(shader_provider_feature_entries(spec));
    }
    if context == CargoFeatureContext::EditorShaders && spec.crates.contains(&"acacia-shader") {
        entries.push("dep:acacia-shader".to_string());
    }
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
    if spec.id == EDITOR_CORE_PACKAGE {
        for required in specs.iter().filter(|pkg| pkg.kind == EnginePackageKind::Required) {
            append_required_package_editor_entries(context, required, &mut entries);
        }
    }
    dedupe_preserving_order(entries)
}

fn append_required_package_editor_entries(
    context: CargoFeatureContext,
    required: &EnginePackageSpec,
    entries: &mut Vec<String>,
) {
    match context {
        CargoFeatureContext::EditorApp => {
            entries.extend(
                required
                    .editor_crates
                    .iter()
                    .map(|editor_crate| format!("dep:{editor_crate}")),
            );
            entries.extend(
                required
                    .editor_app_feature_entries
                    .iter()
                    .map(|entry| (*entry).to_string()),
            );
        }
        CargoFeatureContext::EditorCli => {
            entries.extend(
                required
                    .editor_cli_feature_entries
                    .iter()
                    .map(|entry| (*entry).to_string()),
            );
        }
        CargoFeatureContext::PlayChild => {
            for runtime_crate in required.editor_runtime_crates {
                entries.push(format!("dep:{runtime_crate}"));
                entries.push(format!("{runtime_crate}/runtime"));
            }
            entries.extend(
                required
                    .editor_runtime_feature_entries
                    .iter()
                    .map(|entry| (*entry).to_string()),
            );
        }
        CargoFeatureContext::Acceptance => {
            entries.extend(
                required
                    .acceptance_feature_entries
                    .iter()
                    .map(|entry| (*entry).to_string()),
            );
        }
        _ => {}
    }
}

fn shader_provider_feature_entries(spec: &EnginePackageSpec) -> Vec<String> {
    spec.crates
        .iter()
        .copied()
        .filter(|krate| {
            *krate == "acacia-shader-groups" || *krate == "acacia-shader-aot" || krate.ends_with("-shader-aot")
        })
        .map(|krate| format!("dep:{krate}"))
        .collect()
}

pub(crate) fn shader_provider_crates(spec: &EnginePackageSpec) -> impl Iterator<Item = &'static str> + '_ {
    spec.crates
        .iter()
        .copied()
        .filter(|krate| *krate != "acacia-shader-aot" && krate.ends_with("-shader-aot"))
}

/// The plugin name a crate's editor extensions are declared under: its crate
/// name as Rust spells it.
pub fn editor_plugin_name(editor_crate: &str) -> String {
    editor_crate.replace('-', "_")
}

/// The editor plugins of `packages`' editor crates, for the editor to run
/// for a project that enables them.
pub fn editor_plugins_for_packages<'a>(packages: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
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

pub fn cargo_features_for_packages(context: CargoFeatureContext, packages: &ResolvedEnginePackages) -> Vec<String> {
    let mut features = BTreeSet::new();
    for package in packages.enabled() {
        for feature in cargo_features_for_package(context, package) {
            features.insert((*feature).to_string());
        }
    }
    features.into_iter().collect()
}

/// The eligible base features followed by the package features for a build
/// with `--no-default-features`.
pub fn scoped_cargo_features(context: CargoFeatureContext, packages: &ResolvedEnginePackages) -> Vec<String> {
    base_members_of(context)
        .iter()
        .filter(|member| member.required_packages.iter().all(|id| packages.contains(id)))
        .map(|member| member.name.to_string())
        .chain(cargo_features_for_packages(context, packages))
        .collect()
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
