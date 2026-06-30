use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub mod feature_sync;

pub const REQUIRED_ENGINE_PACKAGE: &str = "acacia-core";
pub const EDITOR_CORE_PACKAGE: &str = "acacia-editor";
pub const PLATFORM_BUILD_PACKAGE: &str = "acacia-platform-build";
pub const EDITOR_BUILD_PROFILE_SCHEMA: u32 = 1;
pub const EDITOR_BUILD_MANIFEST_SCHEMA: u32 = 1;
pub const EDITOR_BUILD_MANIFEST_FILE: &str = "editor-package-build.json";
pub const EDITOR_BUILD_PROFILE_DIR: &str = "crates/acacia-engine-packages/profiles/editor";

const BUNDLED_EDITOR_BUILD_PROFILES: &[(&str, &str)] = &[
    ("2d", include_str!("../profiles/editor/2d.toml")),
    ("3d", include_str!("../profiles/editor/3d.toml")),
    ("core", include_str!("../profiles/editor/core.toml")),
    ("full", include_str!("../profiles/editor/full.toml")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePackageKind {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePackageDomain {
    Core,
    Editor,
    Feature,
    BuildFoundation,
    Platform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnginePackageSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub kind: EnginePackageKind,
    pub domain: EnginePackageDomain,
    pub requires: &'static [&'static str],
    pub runtime_features: &'static [&'static str],
    pub import_features: &'static [&'static str],
    pub scripting_features: &'static [&'static str],
    pub scripting_ffi_features: &'static [&'static str],
    pub editor_features: &'static [&'static str],
    pub editor_manifest_features: &'static [&'static str],
    pub editor_runtime_features: &'static [&'static str],
    pub editor_shell_features: &'static [&'static str],
    pub runtime_feature_entries: &'static [&'static str],
    pub import_feature_entries: &'static [&'static str],
    pub scripting_feature_entries: &'static [&'static str],
    pub scripting_ffi_feature_entries: &'static [&'static str],
    pub editor_feature_entries: &'static [&'static str],
    pub editor_manifest_feature_entries: &'static [&'static str],
    pub editor_runtime_feature_entries: &'static [&'static str],
    pub editor_shell_feature_entries: &'static [&'static str],
}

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageResolutionContext {
    Project,
    EditorBuild,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedCargoFeature {
    pub name: String,
    pub entries: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformBuildTargetSpec {
    pub token: &'static str,
    pub label: &'static str,
    pub package_id: &'static str,
    pub first_target: bool,
    pub run_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResolvedEnginePackages {
    requested: Vec<String>,
    enabled: Vec<String>,
}

impl ResolvedEnginePackages {
    pub fn requested(&self) -> &[String] {
        &self.requested
    }

    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    pub fn contains(&self, id: &str) -> bool {
        self.enabled.iter().any(|enabled| enabled == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EditorBuildProfile {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub packages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEditorBuildProfile {
    pub profile: EditorBuildProfile,
    pub packages: ResolvedEnginePackages,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorPackageBuildManifest {
    pub schema: u32,
    pub mode: String,
    pub requested: Vec<String>,
    pub enabled: Vec<String>,
    pub managed_defines: String,
    pub catalog_hash: String,
}

impl EditorPackageBuildManifest {
    pub fn new(mode: impl Into<String>, packages: &ResolvedEnginePackages) -> Self {
        Self {
            schema: EDITOR_BUILD_MANIFEST_SCHEMA,
            mode: mode.into(),
            requested: packages.requested().to_vec(),
            enabled: packages.enabled().to_vec(),
            managed_defines: managed_engine_package_defines(packages),
            catalog_hash: catalog_hash(),
        }
    }

    pub fn supports(&self, packages: &ResolvedEnginePackages) -> bool {
        packages
            .enabled()
            .iter()
            .all(|package| self.enabled.iter().any(|enabled| enabled == package))
    }

    pub fn missing_packages(&self, packages: &ResolvedEnginePackages) -> Vec<String> {
        packages
            .enabled()
            .iter()
            .filter(|package| !self.enabled.iter().any(|enabled| enabled == *package))
            .cloned()
            .collect()
    }
}

pub fn managed_engine_package_defines(packages: &ResolvedEnginePackages) -> String {
    std::iter::once("ACACIA_ENGINE_PACKAGE_FILTERED".to_string())
        .chain(
            packages
                .enabled()
                .iter()
                .map(|package| managed_engine_package_define(package)),
        )
        .collect::<Vec<_>>()
        .join(";")
}

pub fn managed_engine_package_define(package: &str) -> String {
    let mut define = String::from("ACACIA_ENGINE_PACKAGE_");
    for ch in package.chars() {
        if ch.is_ascii_alphanumeric() {
            define.push(ch.to_ascii_uppercase());
        } else {
            define.push('_');
        }
    }
    define
}

#[derive(Debug, thiserror::Error)]
pub enum EditorBuildProfileError {
    #[error("failed to read editor build profile {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },

    #[error("failed to parse editor build profile {path}: {source}")]
    Parse {
        path: String,
        source: toml::de::Error,
    },

    #[error("editor build profile '{id}' uses schema {actual}; expected {expected}")]
    UnsupportedSchema {
        id: String,
        actual: u32,
        expected: u32,
    },

    #[error("editor build profile id '{0}' is invalid")]
    InvalidId(String),

    #[error("editor build profile file {path} declares id '{id}', expected '{expected}'")]
    FileIdMismatch {
        path: String,
        id: String,
        expected: String,
    },

    #[error("editor build profile '{profile_id}' may only use '*' by itself")]
    WildcardMustBeExclusive { profile_id: String },

    #[error("editor build profile '{profile_id}' has an empty name")]
    EmptyName { profile_id: String },

    #[error("editor build profile '{0}' was not found")]
    MissingProfile(String),

    #[error("{0}")]
    EnginePackages(#[from] EnginePackageError),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnginePackageError {
    #[error("unknown engine package '{0}'")]
    Unknown(String),

    #[error("duplicate engine package '{0}'")]
    Duplicate(String),

    #[error("required engine package '{0}' must not be listed in [engine.packages].enabled")]
    RequiredListed(String),

    #[error("engine package dependency cycle at '{0}'")]
    Cycle(String),
}

const CATALOG_TOML: &str = include_str!("../catalog/packages.toml");
const ENGINE_PACKAGE_CATALOG_SCHEMA: u32 = 1;

#[derive(Debug, serde::Deserialize)]
struct EnginePackageCatalogFile {
    schema: u32,
    packages: Vec<RawEnginePackageSpec>,
}

#[derive(Debug, serde::Deserialize)]
struct RawEnginePackageSpec {
    id: String,
    display_name: String,
    description: String,
    kind: String,
    domain: String,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    runtime_features: Vec<String>,
    #[serde(default)]
    import_features: Vec<String>,
    #[serde(default)]
    scripting_features: Vec<String>,
    #[serde(default)]
    scripting_ffi_features: Vec<String>,
    #[serde(default)]
    editor_features: Vec<String>,
    #[serde(default)]
    editor_manifest_features: Vec<String>,
    #[serde(default)]
    editor_runtime_features: Vec<String>,
    #[serde(default)]
    editor_shell_features: Vec<String>,
    #[serde(default)]
    runtime_feature_entries: Vec<String>,
    #[serde(default)]
    import_feature_entries: Vec<String>,
    #[serde(default)]
    scripting_feature_entries: Vec<String>,
    #[serde(default)]
    scripting_ffi_feature_entries: Vec<String>,
    #[serde(default)]
    editor_feature_entries: Vec<String>,
    #[serde(default)]
    editor_manifest_feature_entries: Vec<String>,
    #[serde(default)]
    editor_runtime_feature_entries: Vec<String>,
    #[serde(default)]
    editor_shell_feature_entries: Vec<String>,
}

fn parsed_catalog() -> &'static [EnginePackageSpec] {
    static CATALOG: OnceLock<&'static [EnginePackageSpec]> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let file = toml::from_str::<EnginePackageCatalogFile>(CATALOG_TOML)
            .unwrap_or_else(|err| panic!("failed to parse engine package catalog: {err}"));
        assert_eq!(
            file.schema, ENGINE_PACKAGE_CATALOG_SCHEMA,
            "engine package catalog schema mismatch"
        );
        validate_raw_catalog(&file.packages);
        let specs = file
            .packages
            .into_iter()
            .map(|raw| {
                let runtime_features = raw.runtime_features;
                let import_features = fallback_features(raw.import_features, &runtime_features);
                let scripting_features =
                    fallback_features(raw.scripting_features, &runtime_features);
                let scripting_ffi_features =
                    fallback_features(raw.scripting_ffi_features, &runtime_features);
                let editor_features = raw.editor_features;
                let editor_manifest_features =
                    fallback_features(raw.editor_manifest_features, &editor_features);
                let editor_runtime_features =
                    fallback_features(raw.editor_runtime_features, &editor_features);
                let editor_shell_features =
                    fallback_features(raw.editor_shell_features, &editor_features);
                EnginePackageSpec {
                    id: leak_string(raw.id),
                    display_name: leak_string(raw.display_name),
                    description: leak_string(raw.description),
                    kind: parse_package_kind(&raw.kind),
                    domain: parse_package_domain(&raw.domain),
                    requires: leak_string_slice(raw.requires),
                    runtime_features: leak_string_slice(runtime_features),
                    import_features: leak_string_slice(import_features),
                    scripting_features: leak_string_slice(scripting_features),
                    scripting_ffi_features: leak_string_slice(scripting_ffi_features),
                    editor_features: leak_string_slice(editor_features),
                    editor_manifest_features: leak_string_slice(editor_manifest_features),
                    editor_runtime_features: leak_string_slice(editor_runtime_features),
                    editor_shell_features: leak_string_slice(editor_shell_features),
                    runtime_feature_entries: leak_string_slice(raw.runtime_feature_entries),
                    import_feature_entries: leak_string_slice(raw.import_feature_entries),
                    scripting_feature_entries: leak_string_slice(raw.scripting_feature_entries),
                    scripting_ffi_feature_entries: leak_string_slice(
                        raw.scripting_ffi_feature_entries,
                    ),
                    editor_feature_entries: leak_string_slice(raw.editor_feature_entries),
                    editor_manifest_feature_entries: leak_string_slice(
                        raw.editor_manifest_feature_entries,
                    ),
                    editor_runtime_feature_entries: leak_string_slice(
                        raw.editor_runtime_feature_entries,
                    ),
                    editor_shell_feature_entries: leak_string_slice(
                        raw.editor_shell_feature_entries,
                    ),
                }
            })
            .collect::<Vec<_>>();
        Box::leak(specs.into_boxed_slice())
    })
}

fn validate_raw_catalog(packages: &[RawEnginePackageSpec]) {
    let mut ids = HashSet::new();
    for package in packages {
        assert!(
            ids.insert(package.id.as_str()),
            "duplicate engine package id {}",
            package.id
        );
        assert!(
            is_valid_package_id(&package.id),
            "invalid engine package id {}",
            package.id
        );
    }
    for package in packages {
        for dep in &package.requires {
            assert!(
                ids.contains(dep.as_str()),
                "engine package {} requires unknown package {}",
                package.id,
                dep
            );
        }
    }
}

fn leak_string(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

fn leak_string_slice(values: Vec<String>) -> &'static [&'static str] {
    let values = values.into_iter().map(leak_string).collect::<Vec<_>>();
    Box::leak(values.into_boxed_slice())
}

fn fallback_features(values: Vec<String>, fallback: &[String]) -> Vec<String> {
    if values.is_empty() {
        fallback.to_vec()
    } else {
        values
    }
}

fn parse_package_kind(value: &str) -> EnginePackageKind {
    match value {
        "required" => EnginePackageKind::Required,
        "optional" => EnginePackageKind::Optional,
        other => panic!("unknown engine package kind {other}"),
    }
}

fn parse_package_domain(value: &str) -> EnginePackageDomain {
    match value {
        "core" => EnginePackageDomain::Core,
        "editor" => EnginePackageDomain::Editor,
        "feature" => EnginePackageDomain::Feature,
        "build-foundation" => EnginePackageDomain::BuildFoundation,
        "platform" => EnginePackageDomain::Platform,
        other => panic!("unknown engine package domain {other}"),
    }
}

fn is_valid_package_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

pub static PLATFORM_BUILD_TARGETS: &[PlatformBuildTargetSpec] = &[
    PlatformBuildTargetSpec {
        token: "macos",
        label: "macOS",
        package_id: "acacia-platform-macos",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "steamos",
        label: "SteamOS",
        package_id: "acacia-platform-steamos",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "fedora",
        label: "Fedora",
        package_id: "acacia-platform-fedora",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "ubuntu",
        label: "Ubuntu",
        package_id: "acacia-platform-ubuntu",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "windows",
        label: "Windows",
        package_id: "acacia-platform-windows",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "linux",
        label: "General Linux",
        package_id: "acacia-platform-linux",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "android",
        label: "Android",
        package_id: "acacia-platform-android",
        first_target: false,
        run_supported: true,
    },
    PlatformBuildTargetSpec {
        token: "ios",
        label: "iOS",
        package_id: "acacia-platform-ios",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "ios-sim",
        label: "iOS Simulator",
        package_id: "acacia-platform-ios-sim",
        first_target: false,
        run_supported: false,
    },
];

pub fn catalog() -> &'static [EnginePackageSpec] {
    parsed_catalog()
}

pub fn package_spec(id: &str) -> Option<&'static EnginePackageSpec> {
    catalog().iter().find(|spec| spec.id == id)
}

pub fn runtime_cargo_features_for_package(id: &str) -> &'static [&'static str] {
    cargo_features_for_package(CargoFeatureContext::Runtime, id)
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
        | CargoFeatureContext::ScriptingFfi => None,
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
    for required in spec.requires {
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

pub fn platform_build_targets() -> &'static [PlatformBuildTargetSpec] {
    PLATFORM_BUILD_TARGETS
}

pub fn platform_build_target(token: &str) -> Option<&'static PlatformBuildTargetSpec> {
    PLATFORM_BUILD_TARGETS
        .iter()
        .find(|target| target.token == token)
}

pub fn enabled_platform_build_targets(
    packages: &ResolvedEnginePackages,
) -> Vec<&'static PlatformBuildTargetSpec> {
    if !packages.contains(PLATFORM_BUILD_PACKAGE) {
        return Vec::new();
    }
    PLATFORM_BUILD_TARGETS
        .iter()
        .filter(|target| packages.contains(target.package_id))
        .collect()
}

pub fn editor_build_profile_root(workspace_root: &Path) -> PathBuf {
    workspace_root.join(EDITOR_BUILD_PROFILE_DIR)
}

pub fn load_editor_build_profile(
    path: impl AsRef<Path>,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path).map_err(|source| EditorBuildProfileError::Read {
        path: path.display().to_string(),
        source,
    })?;
    let profile = parse_editor_build_profile(&text, &path.display().to_string())?;
    if let Some(expected) = path.file_stem().and_then(|stem| stem.to_str()) {
        if profile.id != expected {
            return Err(EditorBuildProfileError::FileIdMismatch {
                path: path.display().to_string(),
                id: profile.id.clone(),
                expected: expected.to_string(),
            });
        }
    }
    Ok(profile)
}

fn parse_editor_build_profile(
    text: &str,
    path: &str,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    let profile: EditorBuildProfile =
        toml::from_str(text).map_err(|source| EditorBuildProfileError::Parse {
            path: path.to_string(),
            source,
        })?;
    validate_editor_build_profile(&profile)?;
    Ok(profile)
}

pub fn load_bundled_editor_build_profile(
    id: &str,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    if !is_valid_editor_profile_id(id) {
        return Err(EditorBuildProfileError::InvalidId(id.to_string()));
    }
    let Some((_, text)) = BUNDLED_EDITOR_BUILD_PROFILES
        .iter()
        .find(|(profile_id, _)| *profile_id == id)
    else {
        return Err(EditorBuildProfileError::MissingProfile(id.to_string()));
    };
    let profile =
        parse_editor_build_profile(text, &format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"))?;
    if profile.id != id {
        return Err(EditorBuildProfileError::FileIdMismatch {
            path: format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"),
            id: profile.id,
            expected: id.to_string(),
        });
    }
    Ok(profile)
}

pub fn list_bundled_editor_build_profiles(
) -> Result<Vec<EditorBuildProfile>, EditorBuildProfileError> {
    let mut profiles = BUNDLED_EDITOR_BUILD_PROFILES
        .iter()
        .map(|(id, text)| {
            let profile =
                parse_editor_build_profile(text, &format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"))?;
            if profile.id != *id {
                return Err(EditorBuildProfileError::FileIdMismatch {
                    path: format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"),
                    id: profile.id,
                    expected: (*id).to_string(),
                });
            }
            Ok(profile)
        })
        .collect::<Result<Vec<_>, _>>()?;
    profiles.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(profiles)
}

pub fn load_named_editor_build_profile(
    profile_root: &Path,
    id: &str,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    if !is_valid_editor_profile_id(id) {
        return Err(EditorBuildProfileError::InvalidId(id.to_string()));
    }
    let path = profile_root.join(format!("{id}.toml"));
    if !path.exists() {
        return Err(EditorBuildProfileError::MissingProfile(id.to_string()));
    }
    load_editor_build_profile(path)
}

pub fn list_editor_build_profiles(
    profile_root: &Path,
) -> Result<Vec<EditorBuildProfile>, EditorBuildProfileError> {
    let mut profiles = Vec::new();
    let entries =
        std::fs::read_dir(profile_root).map_err(|source| EditorBuildProfileError::Read {
            path: profile_root.display().to_string(),
            source,
        })?;
    for entry in entries {
        let entry = entry.map_err(|source| EditorBuildProfileError::Read {
            path: profile_root.display().to_string(),
            source,
        })?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
            profiles.push(load_editor_build_profile(path)?);
        }
    }
    profiles.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(profiles)
}

pub fn resolve_editor_build_profile(
    profile_root: &Path,
    id: &str,
) -> Result<ResolvedEditorBuildProfile, EditorBuildProfileError> {
    let profile = load_named_editor_build_profile(profile_root, id)?;
    resolve_loaded_editor_build_profile(profile)
}

pub fn resolve_bundled_editor_build_profile(
    id: &str,
) -> Result<ResolvedEditorBuildProfile, EditorBuildProfileError> {
    let profile = load_bundled_editor_build_profile(id)?;
    resolve_loaded_editor_build_profile(profile)
}

fn resolve_loaded_editor_build_profile(
    profile: EditorBuildProfile,
) -> Result<ResolvedEditorBuildProfile, EditorBuildProfileError> {
    let packages = resolve_engine_packages_for_context(
        PackageResolutionContext::EditorBuild,
        expand_editor_profile_packages(&profile)?,
    )?;
    Ok(ResolvedEditorBuildProfile { profile, packages })
}

pub fn resolve_custom_editor_build_packages<I, S>(
    packages: I,
) -> Result<ResolvedEnginePackages, EditorBuildProfileError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    resolve_engine_packages_for_context(PackageResolutionContext::EditorBuild, packages)
        .map_err(EditorBuildProfileError::from)
}

pub fn catalog_hash() -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for spec in catalog() {
        feed_hash(&mut hash, spec.id);
        feed_hash(&mut hash, spec.display_name);
        feed_hash(&mut hash, spec.description);
        feed_hash(&mut hash, engine_package_kind_token(spec.kind));
        feed_hash(&mut hash, engine_package_domain_token(spec.domain));
        for required in spec.requires {
            feed_hash(&mut hash, required);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.runtime_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.import_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.scripting_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.scripting_ffi_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_manifest_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_runtime_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_shell_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.runtime_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.import_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.scripting_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.scripting_ffi_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_manifest_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_runtime_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_shell_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "\n");
    }
    format!("{hash:016x}")
}

pub fn editor_package_manifest_candidates_from_executable(executable: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(macos_dir) = executable.parent() {
        if macos_dir.file_name().and_then(|name| name.to_str()) == Some("MacOS") {
            if let Some(contents_dir) = macos_dir.parent() {
                candidates.push(
                    contents_dir
                        .join("Resources")
                        .join(EDITOR_BUILD_MANIFEST_FILE),
                );
            }
        }
        candidates.push(macos_dir.join(EDITOR_BUILD_MANIFEST_FILE));
    }
    candidates
}

fn validate_editor_build_profile(
    profile: &EditorBuildProfile,
) -> Result<(), EditorBuildProfileError> {
    if profile.schema != EDITOR_BUILD_PROFILE_SCHEMA {
        return Err(EditorBuildProfileError::UnsupportedSchema {
            id: profile.id.clone(),
            actual: profile.schema,
            expected: EDITOR_BUILD_PROFILE_SCHEMA,
        });
    }
    if !is_valid_editor_profile_id(&profile.id) {
        return Err(EditorBuildProfileError::InvalidId(profile.id.clone()));
    }
    if profile.name.trim().is_empty() {
        return Err(EditorBuildProfileError::EmptyName {
            profile_id: profile.id.clone(),
        });
    }
    Ok(())
}

fn expand_editor_profile_packages(
    profile: &EditorBuildProfile,
) -> Result<Vec<String>, EditorBuildProfileError> {
    if profile.packages.iter().any(|package| package == "*") {
        if profile.packages.len() != 1 {
            return Err(EditorBuildProfileError::WildcardMustBeExclusive {
                profile_id: profile.id.clone(),
            });
        }
        return Ok(catalog()
            .iter()
            .filter(|spec| {
                spec.kind == EnginePackageKind::Optional
                    && spec.domain != EnginePackageDomain::Editor
            })
            .map(|spec| spec.id.to_string())
            .collect());
    }
    Ok(profile.packages.clone())
}

fn is_valid_editor_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn feed_hash(hash: &mut u64, text: &str) {
    for byte in text.bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x100000001b3);
    }
}

fn engine_package_kind_token(kind: EnginePackageKind) -> &'static str {
    match kind {
        EnginePackageKind::Required => "required",
        EnginePackageKind::Optional => "optional",
    }
}

fn engine_package_domain_token(domain: EnginePackageDomain) -> &'static str {
    match domain {
        EnginePackageDomain::Core => "core",
        EnginePackageDomain::Editor => "editor",
        EnginePackageDomain::Feature => "feature",
        EnginePackageDomain::BuildFoundation => "build-foundation",
        EnginePackageDomain::Platform => "platform",
    }
}

pub fn resolve_engine_packages<I, S>(
    enabled: I,
) -> Result<ResolvedEnginePackages, EnginePackageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    resolve_engine_packages_for_context(PackageResolutionContext::Project, enabled)
}

pub fn resolve_editor_engine_packages<I, S>(
    enabled: I,
) -> Result<ResolvedEnginePackages, EnginePackageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    resolve_engine_packages_for_context(PackageResolutionContext::EditorBuild, enabled)
}

pub fn resolve_engine_packages_for_context<I, S>(
    context: PackageResolutionContext,
    enabled: I,
) -> Result<ResolvedEnginePackages, EnginePackageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut requested = Vec::new();
    let mut seen_requested = HashSet::new();
    for id in enabled {
        let id = id.as_ref().trim();
        if id.is_empty() {
            continue;
        }
        let Some(spec) = package_spec(id) else {
            return Err(EnginePackageError::Unknown(id.to_string()));
        };
        if spec.kind == EnginePackageKind::Required {
            return Err(EnginePackageError::RequiredListed(id.to_string()));
        }
        if !seen_requested.insert(id.to_string()) {
            return Err(EnginePackageError::Duplicate(id.to_string()));
        }
        requested.push(id.to_string());
    }

    let mut enabled_set = BTreeSet::new();
    for root in context.required_roots() {
        enable_package(root, &mut enabled_set, &mut Vec::new())?;
    }
    for id in &requested {
        enable_package(id, &mut enabled_set, &mut Vec::new())?;
    }

    Ok(ResolvedEnginePackages {
        requested,
        enabled: enabled_set.into_iter().collect(),
    })
}

impl PackageResolutionContext {
    fn required_roots(self) -> &'static [&'static str] {
        match self {
            Self::Project => &[REQUIRED_ENGINE_PACKAGE],
            Self::EditorBuild => &[REQUIRED_ENGINE_PACKAGE, EDITOR_CORE_PACKAGE],
        }
    }
}

fn enable_package(
    id: &str,
    enabled: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
) -> Result<(), EnginePackageError> {
    let Some(spec) = package_spec(id) else {
        return Err(EnginePackageError::Unknown(id.to_string()));
    };
    if stack.iter().any(|entry| entry == id) {
        return Err(EnginePackageError::Cycle(id.to_string()));
    }
    if enabled.contains(id) {
        return Ok(());
    }
    stack.push(id.to_string());
    for dep in spec.requires {
        enable_package(dep, enabled, stack)?;
    }
    stack.pop();
    enabled.insert(spec.id.to_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACACIA_EDITOR_CARGO_TOML: &str = include_str!("../../acacia-editor/Cargo.toml");
    const ACACIA_EDITOR_MANIFEST_CARGO_TOML: &str =
        include_str!("../../acacia-editor-manifest/Cargo.toml");
    const ACACIA_EDITOR_RUNTIME_CARGO_TOML: &str =
        include_str!("../../acacia-editor-runtime/Cargo.toml");
    const ACACIA_EDITOR_SHELL_CARGO_TOML: &str =
        include_str!("../../acacia-editor-shell/Cargo.toml");
    const ACACIA_IMPORT_CARGO_TOML: &str = include_str!("../../acacia-import/Cargo.toml");
    const ACACIA_RUNTIME_CARGO_TOML: &str = include_str!("../../acacia-runtime/Cargo.toml");
    const ACACIA_SCRIPTING_CARGO_TOML: &str = include_str!("../../acacia-scripting/Cargo.toml");
    const ACACIA_SCRIPTING_FFI_CARGO_TOML: &str =
        include_str!("../../acacia-scripting-ffi/Cargo.toml");

    fn cargo_feature_names(manifest: &str) -> BTreeSet<String> {
        let manifest = manifest.parse::<toml::Value>().unwrap();
        manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .unwrap()
            .keys()
            .cloned()
            .collect()
    }

    fn cargo_feature_entries(manifest: &str, feature: &str) -> Vec<String> {
        let manifest = manifest.parse::<toml::Value>().unwrap();
        manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .and_then(|features| features.get(feature))
            .and_then(toml::Value::as_array)
            .unwrap_or_else(|| panic!("missing feature {feature}"))
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .unwrap_or_else(|| panic!("feature {feature} contains non-string entry"))
                    .to_string()
            })
            .collect()
    }

    fn catalog_runtime_features() -> BTreeSet<&'static str> {
        catalog()
            .iter()
            .flat_map(|spec| spec.runtime_features.iter().copied())
            .collect()
    }

    fn catalog_features(context: CargoFeatureContext) -> BTreeSet<&'static str> {
        catalog()
            .iter()
            .flat_map(|spec| cargo_features_for_package(context, spec.id).iter().copied())
            .collect()
    }

    #[test]
    fn project_resolution_includes_core_and_transitive_dependencies() {
        let resolved = resolve_engine_packages(["acacia-ui"]).unwrap();
        assert!(resolved.contains("acacia-core"));
        assert!(!resolved.contains("acacia-editor"));
        assert!(resolved.contains("acacia-ui"));
        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(!resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-render3d"));
    }

    #[test]
    fn editor_build_resolution_adds_editor_host_package() {
        let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
        assert!(resolved.contains("acacia-core"));
        assert!(resolved.contains("acacia-editor"));
        assert!(resolved.contains("acacia-ui"));
        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(!resolved.contains("acacia-render2d"));
    }

    #[test]
    fn rejects_unknown_package_ids() {
        let err = resolve_engine_packages(["does-not-exist"]).unwrap_err();
        assert_eq!(
            err,
            EnginePackageError::Unknown("does-not-exist".to_string())
        );
    }

    #[test]
    fn rejects_duplicate_requested_packages() {
        let err = resolve_engine_packages(["acacia-ui", "acacia-ui"]).unwrap_err();
        assert_eq!(err, EnginePackageError::Duplicate("acacia-ui".to_string()));
    }

    #[test]
    fn rejects_required_package_in_enabled_list() {
        let err = resolve_engine_packages(["acacia-core"]).unwrap_err();
        assert_eq!(
            err,
            EnginePackageError::RequiredListed("acacia-core".to_string())
        );
        assert!(resolve_engine_packages(["acacia-editor"])
            .unwrap()
            .contains("acacia-editor"));
    }

    #[test]
    fn ui_is_general_and_does_not_require_2d_or_3d_rendering() {
        let spec = package_spec("acacia-ui").unwrap();
        assert!(!spec.requires.contains(&"acacia-render2d"));
        assert!(!spec.requires.contains(&"acacia-render3d"));
    }

    #[test]
    fn bundled_profiles_do_not_list_required_packages() {
        for profile in list_bundled_editor_build_profiles().unwrap() {
            if profile.packages == ["*"] {
                continue;
            }
            assert!(!profile
                .packages
                .iter()
                .any(|id| id == REQUIRED_ENGINE_PACKAGE));
            assert!(!profile.packages.iter().any(|id| id == EDITOR_CORE_PACKAGE));
            resolve_engine_packages(profile.packages.iter().map(String::as_str)).unwrap();
        }
    }

    #[test]
    fn render2d_package_owns_tilemap_and_lighting_runtime() {
        let resolved = resolve_engine_packages(["acacia-render2d"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render2d"));

        let shared_features = runtime_cargo_features_for_package("acacia-render");
        assert!(shared_features.contains(&"acacia-render"));
        let features = runtime_cargo_features_for_package("acacia-render2d");
        assert_eq!(features, ["acacia-render2d"]);
    }

    #[test]
    fn render3d_package_depends_on_shared_rendering() {
        let resolved = resolve_engine_packages(["acacia-render3d"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render3d"));
        assert!(runtime_cargo_features_for_package("acacia-render").contains(&"acacia-render"));
        assert!(runtime_cargo_features_for_package("acacia-render3d").contains(&"acacia-render3d"));
    }

    #[test]
    fn editor_cargo_features_follow_resolved_package_set() {
        let resolved = resolve_editor_engine_packages(["acacia-ui", "acacia-render2d"]).unwrap();
        let features = editor_cargo_features_for_packages(&resolved);

        assert!(features.contains(&"editor-package-acacia-input".to_string()));
        assert!(features.contains(&"editor-package-acacia-render".to_string()));
        assert!(features.contains(&"editor-package-acacia-render2d".to_string()));
        assert!(features.contains(&"editor-package-acacia-ui".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render3d".to_string()));
        assert!(!features.contains(&"editor-package-acacia-audio".to_string()));
    }

    #[test]
    fn ui_package_stays_render_dimension_neutral_for_editor_builds() {
        let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
        let features = editor_cargo_features_for_packages(&resolved);

        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-ui"));
        assert!(!resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-render3d"));
        assert!(features.contains(&"editor-package-acacia-input".to_string()));
        assert!(features.contains(&"editor-package-acacia-render".to_string()));
        assert!(features.contains(&"editor-package-acacia-ui".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render2d".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render3d".to_string()));
    }

    #[test]
    fn catalog_runtime_features_are_declared_and_forwarded_to_scripting() {
        let runtime_manifest_features = cargo_feature_names(ACACIA_RUNTIME_CARGO_TOML);
        let scripting_features = cargo_feature_names(ACACIA_SCRIPTING_CARGO_TOML);
        let scripting_ffi_features = cargo_feature_names(ACACIA_SCRIPTING_FFI_CARGO_TOML);

        for feature in catalog_runtime_features() {
            assert!(
                runtime_manifest_features.contains(feature),
                "acacia-runtime must declare catalog runtime feature {feature}"
            );
            assert!(
                scripting_features.contains(feature),
                "acacia-scripting must declare catalog runtime feature {feature}"
            );
            assert!(
                scripting_ffi_features.contains(feature),
                "acacia-scripting-ffi must declare catalog runtime feature {feature}"
            );

            let runtime_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, feature);
            assert!(
                runtime_entries
                    .iter()
                    .any(|entry| entry == &format!("acacia-scripting/{feature}")),
                "acacia-runtime feature {feature} must forward to acacia-scripting"
            );

            let scripting_entries = cargo_feature_entries(ACACIA_SCRIPTING_CARGO_TOML, feature);
            assert!(
                scripting_entries
                    .iter()
                    .any(|entry| entry == &format!("acacia-scripting-ffi/{feature}")),
                "acacia-scripting feature {feature} must forward to acacia-scripting-ffi"
            );
        }
    }

    #[test]
    fn catalog_import_features_are_declared_and_editor_forwarded() {
        let import_features = cargo_feature_names(ACACIA_IMPORT_CARGO_TOML);
        let editor_features = cargo_feature_names(ACACIA_EDITOR_CARGO_TOML);

        for spec in catalog() {
            for import_feature in spec.import_features {
                assert!(
                    import_features.contains(*import_feature),
                    "acacia-import must declare catalog import feature {import_feature}"
                );
            }
            for editor_feature in spec.editor_features {
                assert!(
                    editor_features.contains(*editor_feature),
                    "acacia-editor must declare catalog editor feature {editor_feature}"
                );
                let entries = cargo_feature_entries(ACACIA_EDITOR_CARGO_TOML, editor_feature);
                for import_feature in spec.import_features {
                    assert!(
                        entries
                            .iter()
                            .any(|entry| entry == &format!("acacia-import/{import_feature}")),
                        "acacia-editor feature {editor_feature} must forward import feature {import_feature}"
                    );
                }
            }
        }
    }

    #[test]
    fn catalog_editor_features_are_declared_across_editor_crates() {
        let manifests = [
            (
                "acacia-editor",
                CargoFeatureContext::Editor,
                ACACIA_EDITOR_CARGO_TOML,
            ),
            (
                "acacia-editor-manifest",
                CargoFeatureContext::EditorManifest,
                ACACIA_EDITOR_MANIFEST_CARGO_TOML,
            ),
            (
                "acacia-editor-runtime",
                CargoFeatureContext::EditorRuntime,
                ACACIA_EDITOR_RUNTIME_CARGO_TOML,
            ),
            (
                "acacia-editor-shell",
                CargoFeatureContext::EditorShell,
                ACACIA_EDITOR_SHELL_CARGO_TOML,
            ),
        ];

        for (crate_name, context, manifest) in manifests {
            let declared = cargo_feature_names(manifest);
            for feature in catalog_features(context) {
                assert!(
                    declared.contains(feature),
                    "{crate_name} must declare catalog editor feature {feature}"
                );
            }
        }
    }

    #[test]
    fn editor_shell_forwards_catalog_editor_features_to_runtime_manifest_and_core() {
        for spec in catalog() {
            for shell_feature in spec.editor_shell_features {
                let entries = cargo_feature_entries(ACACIA_EDITOR_SHELL_CARGO_TOML, shell_feature);
                for expected in spec
                    .editor_features
                    .iter()
                    .map(|feature| {
                        if spec.id == "acacia-editor" {
                            "dep:acacia-editor".to_string()
                        } else {
                            format!("acacia-editor?/{feature}")
                        }
                    })
                    .chain(
                        spec.editor_manifest_features
                            .iter()
                            .map(|feature| format!("acacia-editor-manifest/{feature}")),
                    )
                    .chain(
                        spec.editor_runtime_features
                            .iter()
                            .map(|feature| format!("acacia-editor-runtime/{feature}")),
                    )
                {
                    assert!(
                        entries.iter().any(|entry| entry == &expected),
                        "acacia-editor-shell feature {shell_feature} must include {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn import_features_follow_catalog_dependencies() {
        for spec in catalog() {
            for import_feature in spec.import_features {
                let entries = cargo_feature_entries(ACACIA_IMPORT_CARGO_TOML, import_feature);
                for required in spec.requires {
                    for required_feature in package_spec(required).unwrap().import_features {
                        assert!(
                            entries.iter().any(|entry| entry == required_feature),
                            "acacia-import feature {import_feature} must include required feature {required_feature}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn runtime_features_follow_catalog_dependencies() {
        for spec in catalog() {
            for runtime_feature in spec.runtime_features {
                let entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, runtime_feature);
                for required in spec.requires {
                    for required_feature in package_spec(required).unwrap().runtime_features {
                        assert!(
                            entries.iter().any(|entry| entry == required_feature),
                            "acacia-runtime feature {runtime_feature} must include required feature {required_feature}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn editor_shell_features_follow_catalog_dependencies() {
        for spec in catalog() {
            for editor_feature in spec.editor_shell_features {
                let entries = cargo_feature_entries(ACACIA_EDITOR_SHELL_CARGO_TOML, editor_feature);
                for required in spec.requires {
                    for required_feature in package_spec(required).unwrap().editor_shell_features {
                        assert!(
                            entries.iter().any(|entry| entry == required_feature),
                            "acacia-editor-shell feature {editor_feature} must include required feature {required_feature}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn editor_runtime_features_forward_catalog_runtime_features() {
        for spec in catalog() {
            for editor_feature in spec.editor_runtime_features {
                let entries =
                    cargo_feature_entries(ACACIA_EDITOR_RUNTIME_CARGO_TOML, editor_feature);
                assert!(
                    entries
                        .iter()
                        .any(|entry| spec.editor_features.iter().any(|feature| {
                            let expected = if spec.id == "acacia-editor" {
                                "dep:acacia-editor".to_string()
                            } else {
                                format!("acacia-editor?/{feature}")
                            };
                            entry == &expected
                        })),
                    "acacia-editor-runtime feature {editor_feature} must forward to acacia-editor"
                );
                for runtime_feature in spec.runtime_features {
                    assert!(
                        entries
                            .iter()
                            .any(|entry| entry == &format!("acacia-runtime/{runtime_feature}")),
                        "acacia-editor-runtime feature {editor_feature} must forward runtime feature {runtime_feature}"
                    );
                }
            }
        }
    }

    #[test]
    fn generated_package_features_match_committed_cargo_manifests() {
        let manifests = [
            (
                CargoFeatureContext::Runtime,
                ACACIA_RUNTIME_CARGO_TOML,
                "acacia-runtime",
            ),
            (
                CargoFeatureContext::Import,
                ACACIA_IMPORT_CARGO_TOML,
                "acacia-import",
            ),
            (
                CargoFeatureContext::Scripting,
                ACACIA_SCRIPTING_CARGO_TOML,
                "acacia-scripting",
            ),
            (
                CargoFeatureContext::ScriptingFfi,
                ACACIA_SCRIPTING_FFI_CARGO_TOML,
                "acacia-scripting-ffi",
            ),
            (
                CargoFeatureContext::Editor,
                ACACIA_EDITOR_CARGO_TOML,
                "acacia-editor",
            ),
            (
                CargoFeatureContext::EditorManifest,
                ACACIA_EDITOR_MANIFEST_CARGO_TOML,
                "acacia-editor-manifest",
            ),
            (
                CargoFeatureContext::EditorRuntime,
                ACACIA_EDITOR_RUNTIME_CARGO_TOML,
                "acacia-editor-runtime",
            ),
            (
                CargoFeatureContext::EditorShell,
                ACACIA_EDITOR_SHELL_CARGO_TOML,
                "acacia-editor-shell",
            ),
        ];

        for (context, manifest, crate_name) in manifests {
            if let Some(default_features) = generated_default_cargo_features_for_context(context) {
                assert_eq!(
                    cargo_feature_entries(manifest, "default"),
                    default_features,
                    "{crate_name} default feature must be generated from the package catalog"
                );
            }
            for generated in generated_cargo_features_for_context(context) {
                assert_eq!(
                    cargo_feature_entries(manifest, &generated.name),
                    generated.entries,
                    "{crate_name} feature {} must be generated from the package catalog",
                    generated.name
                );
            }
        }
    }

    #[test]
    fn terrain_is_its_own_3d_render_package() {
        let resolved = resolve_engine_packages(["acacia-terrain"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render3d"));
        assert!(resolved.contains("acacia-terrain"));
        let features = runtime_cargo_features_for_package("acacia-terrain");
        assert_eq!(features, ["acacia-terrain"]);
    }

    #[test]
    fn cloth_is_its_own_3d_package() {
        let resolved = resolve_engine_packages(["acacia-cloth"]).unwrap();
        assert!(resolved.contains("acacia-render3d"));
        assert!(resolved.contains("acacia-physics3d"));
        assert!(resolved.contains("acacia-cloth"));
        assert!(runtime_cargo_features_for_package("acacia-cloth").contains(&"acacia-cloth"));
    }

    #[test]
    fn behavior_and_collections_are_explicit_feature_packages() {
        let resolved = resolve_engine_packages(["acacia-behavior", "acacia-collections"]).unwrap();
        assert!(resolved.contains("acacia-behavior"));
        assert!(resolved.contains("acacia-collections"));
        assert!(runtime_cargo_features_for_package("acacia-behavior").contains(&"acacia-behavior"));
        assert!(runtime_cargo_features_for_package("acacia-collections")
            .contains(&"acacia-collections"));
    }

    #[test]
    fn timeline_includes_audio_track_dependency() {
        let resolved = resolve_engine_packages(["acacia-timeline"]).unwrap();
        assert!(resolved.contains("acacia-animation"));
        assert!(resolved.contains("acacia-audio"));
        assert!(resolved.contains("acacia-timeline"));
    }

    #[test]
    fn platform_build_package_registers_no_target_by_itself() {
        let resolved = resolve_engine_packages([PLATFORM_BUILD_PACKAGE]).unwrap();
        assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
        assert!(enabled_platform_build_targets(&resolved).is_empty());
    }

    #[test]
    fn platform_targets_are_package_filtered() {
        let resolved = resolve_engine_packages(["acacia-platform-macos"]).unwrap();
        let targets = enabled_platform_build_targets(&resolved);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].token, "macos");
        assert_eq!(targets[0].package_id, "acacia-platform-macos");
        assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
        assert!(!targets.iter().any(|target| target.token == "linux"));
    }

    #[test]
    fn managed_defines_cover_transitive_enabled_packages() {
        let resolved = resolve_engine_packages(["acacia-ui", "acacia-render2d"]).unwrap();
        let defines = managed_engine_package_defines(&resolved);
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
        assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_EDITOR"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
        assert_eq!(
            managed_engine_package_define("acacia-particles2d"),
            "ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
        );
    }

    #[test]
    fn editor_build_managed_defines_include_editor_host_package() {
        let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
        let defines = managed_engine_package_defines(&resolved);

        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_EDITOR"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    }

    #[test]
    fn editor_profile_tomls_resolve_through_catalog() {
        let root = editor_build_profile_root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .as_path(),
        );
        let profiles = list_editor_build_profiles(&root).unwrap();
        let ids = profiles
            .iter()
            .map(|profile| profile.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(ids, ["2d", "3d", "core", "full"]);

        let core = resolve_editor_build_profile(&root, "core").unwrap();
        assert!(core.packages.requested().is_empty());
        assert!(core.packages.contains(REQUIRED_ENGINE_PACKAGE));
        assert!(core.packages.contains(EDITOR_CORE_PACKAGE));
        assert!(!core.packages.contains("acacia-input"));
        assert!(!core.packages.contains("acacia-render"));
        assert!(!core.packages.contains("acacia-storage"));
        assert!(!core.packages.contains("acacia-ui"));
        assert!(!core.packages.contains("acacia-render2d"));
        assert!(!core.packages.contains("acacia-render3d"));

        let two_d = resolve_editor_build_profile(&root, "2d").unwrap();
        assert!(two_d.packages.contains("acacia-render2d"));
        assert!(two_d.packages.contains("acacia-render"));
        assert!(!two_d.packages.contains("acacia-render3d"));

        let three_d = resolve_editor_build_profile(&root, "3d").unwrap();
        assert!(three_d.packages.contains("acacia-render3d"));
        assert!(three_d.packages.contains("acacia-terrain"));
        assert!(!three_d.packages.contains("acacia-render2d"));
    }

    #[test]
    fn editor_profiles_list_only_requested_optional_roots() {
        let root = editor_build_profile_root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .as_path(),
        );
        for profile in list_editor_build_profiles(&root).unwrap() {
            if profile.packages == ["*"] {
                continue;
            }
            for package in &profile.packages {
                let spec = package_spec(package).unwrap_or_else(|| {
                    panic!(
                        "editor profile {} lists unknown package {package}",
                        profile.id
                    )
                });
                assert_eq!(
                    spec.kind,
                    EnginePackageKind::Optional,
                    "editor profile {} must not list required package {package}",
                    profile.id
                );
            }
        }
    }

    #[test]
    fn full_editor_profile_expands_all_optional_catalog_packages() {
        let root = editor_build_profile_root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .as_path(),
        );
        let full = resolve_editor_build_profile(&root, "full").unwrap();

        for spec in catalog() {
            assert!(
                full.packages.contains(spec.id),
                "full editor profile should include {}",
                spec.id
            );
        }
        assert!(full.packages.contains(EDITOR_CORE_PACKAGE));
        assert!(!full
            .packages
            .requested()
            .iter()
            .any(|package| package == EDITOR_CORE_PACKAGE));
        assert_eq!(
            full.packages.requested().len(),
            catalog()
                .iter()
                .filter(|spec| {
                    spec.kind == EnginePackageKind::Optional
                        && spec.domain != EnginePackageDomain::Editor
                })
                .count()
        );
    }

    #[test]
    fn editor_package_build_manifest_reports_missing_packages() {
        let full = resolve_engine_packages(["acacia-render3d"]).unwrap();
        let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
        let manifest = EditorPackageBuildManifest::new("core", &core);

        assert!(!manifest.supports(&full));
        assert_eq!(
            manifest.missing_packages(&full),
            vec!["acacia-render".to_string(), "acacia-render3d".to_string()]
        );
    }

    #[test]
    fn editor_manifest_path_candidates_cover_app_and_plain_binary() {
        let app_exe = Path::new("/tmp/acacia.app/Contents/MacOS/acacia");
        let candidates = editor_package_manifest_candidates_from_executable(app_exe);
        assert_eq!(
            candidates,
            vec![
                PathBuf::from("/tmp/acacia.app/Contents/Resources/editor-package-build.json"),
                PathBuf::from("/tmp/acacia.app/Contents/MacOS/editor-package-build.json")
            ]
        );

        let binary = Path::new("/tmp/target/debug/acacia-editor-shell");
        assert_eq!(
            editor_package_manifest_candidates_from_executable(binary),
            vec![PathBuf::from("/tmp/target/debug/editor-package-build.json")]
        );
    }
}
