use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use acacia_core::AssetId;
use acacia_engine_packages::{EnginePackageError, ResolvedEnginePackages, resolve_engine_packages};
use serde::{Deserialize, Serialize};

use crate::play_plan::{PlayNameError, PlayPlan, PlayPlanError, validate_play_name};

mod build_config;
mod engine_packages;
mod graphics_config;
mod launch;
mod native_build;
mod native_plugin_dep;
mod rename;
pub use build_config::{
    BuildFeaturesSection, BuildHostKind, BuildHostProfile, BuildHostSection, BuildReleaseSection,
    DEFAULT_BARE_HEAP_BYTES, HostProfileSelectError, HostSelection, TracingLevel,
};
pub use engine_packages::{engine_packages_manifest_bytes, engine_packages_value};
pub use graphics_config::GraphicsSection;
pub use launch::LaunchTableError;
pub use native_build::{NativeBuildStep, VALID_NATIVE_BUILD_TARGETS};
pub use native_plugin_dep::{NativePluginDep, NativePluginSource};
pub use rename::{ProjectRenameResult, rename_project, write_manifest_save_name};

/// File extension (without leading dot) of an Acacia project manifest.
pub const PROJECT_MANIFEST_EXTENSION: &str = "acaprj";

/// Legacy manifest filename no longer supported by Acacia.
const LEGACY_MANIFEST_FILE: &str = "acacia.toml";

/// Canonical manifest filename for a project named `name`.
#[must_use]
pub fn project_manifest_filename(name: &str) -> String {
    format!("{name}.{PROJECT_MANIFEST_EXTENSION}")
}

/// Whether `path`'s file name has the `<stem>.acaprj` form (not a dotfile and
/// non-empty stem). Does not touch the filesystem.
#[must_use]
pub fn is_project_manifest_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    !name.starts_with('.')
        && name
            .strip_suffix(&format!(".{PROJECT_MANIFEST_EXTENSION}"))
            .is_some_and(|stem| !stem.is_empty())
}

/// Extract and validate the project name (file stem) from a `<name>.acaprj`
/// manifest path.
pub fn manifest_name_from_path(path: &Path) -> Result<String, ManifestError> {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return Err(InvalidProjectName.into());
    };
    let Some(stem) = name.strip_suffix(&format!(".{PROJECT_MANIFEST_EXTENSION}")) else {
        return Err(InvalidProjectName.into());
    };
    if name.starts_with('.') {
        return Err(InvalidProjectName.into());
    }
    validate_project_name(stem)?;
    Ok(stem.to_owned())
}

/// Locate the single `<project-name>.acaprj` manifest file at `project_dir`.
///
/// Ignores dot-prefixed entries (such as `.hidden.acaprj`) and directories
/// named `*.acaprj`. Fails if zero or multiple manifests exist, with a
/// dedicated error when a legacy `acacia.toml` is present without `.acaprj`.
pub fn find_project_manifest(project_dir: &Path) -> Result<PathBuf, ManifestError> {
    let entries = match std::fs::read_dir(project_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ManifestError::NotFound(project_dir.display().to_string()));
        }
        Err(error) => return Err(ManifestError::IO(error)),
    };
    let mut matches = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if is_project_manifest_path(&path) && path.is_file() {
            matches.push(path);
        }
    }
    matches.sort();
    match matches.len() {
        0 => {
            if project_dir.join(LEGACY_MANIFEST_FILE).is_file() {
                Err(ManifestError::LegacyManifestFound {
                    dir: project_dir.display().to_string(),
                })
            } else {
                Err(ManifestError::NotFound(project_dir.display().to_string()))
            }
        }
        1 => Ok(matches.pop().expect("single match")),
        _ => {
            let manifests = matches
                .iter()
                .filter_map(|path| path.file_name().and_then(|name| name.to_str()))
                .map(str::to_owned)
                .collect();
            Err(ManifestError::MultipleManifests {
                dir: project_dir.display().to_string(),
                manifests,
            })
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error(transparent)]
    InvalidProjectName(#[from] InvalidProjectName),

    #[error("invalid [project].save_name '{name}': {source}")]
    InvalidSaveName {
        name: String,
        #[source]
        source: InvalidProjectName,
    },

    #[error("failed to edit project manifest TOML: {0}")]
    EditToml(#[source] Box<toml_edit::TomlError>),

    #[error("[project] in the project manifest must be a table")]
    ProjectSectionNotTable,

    #[error("failed to parse project manifest: {0}")]
    Parse(#[from] toml::de::Error),

    #[error("I/O error reading manifest: {0}")]
    IO(#[from] std::io::Error),

    #[error("failed to parse settings file {path}: {source}")]
    SettingsParse { path: String, source: toml::de::Error },

    #[error("no *.acaprj manifest found in {0}")]
    NotFound(String),

    #[error(
        "found legacy acacia.toml in {dir} and no *.acaprj manifest; \
         rename acacia.toml to <project-name>.acaprj and remove [project].name"
    )]
    LegacyManifestFound { dir: String },

    #[error("multiple *.acaprj manifests found in {dir}: {} (keep only one)", manifests.join(", "))]
    MultipleManifests { dir: String, manifests: Vec<String> },

    #[error(
        "project in {dir} has an unfinished package refresh; \
         open the project in the editor once to finish recovery before renaming"
    )]
    PendingPackageRefresh { dir: String },

    #[error("project manifest must declare [engine.packages]")]
    MissingEnginePackages,

    #[error("invalid {field} path '{path}': {reason}")]
    InvalidBundlePath {
        field: String,
        path: String,
        reason: &'static str,
    },

    #[error("invalid native plugin '{plugin}': {reason}")]
    InvalidNativePluginLibrary { plugin: String, reason: String },

    #[error("the play plan name '{plan}' {source}")]
    InvalidPlayPlanName { plan: String, source: PlayNameError },

    #[error("invalid play plan '{plan}': {source}")]
    InvalidPlayPlan { plan: String, source: Box<PlayPlanError> },

    #[error("invalid [launch] table: {0}")]
    InvalidLaunchTable(#[from] LaunchTableError),

    #[error("{0}")]
    EnginePackages(#[from] EnginePackageError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("project name must use lowercase letters and digits separated by single hyphens, like 'project-name'")]
pub struct InvalidProjectName;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectDirectoryStatus {
    Valid,
    DirectoryMissing,
    ManifestMissing,
    ManifestInvalid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectPathError {
    Empty,
    Invalid,
}

pub fn default_projects_root(home_dir: Option<&Path>) -> PathBuf {
    home_dir
        .map(|home| home.join("Documents").join("Acacia"))
        .unwrap_or_else(|| PathBuf::from("Documents/Acacia"))
}

/// The folder new packages go in until the launcher names another:
/// `Packages` in the projects folder.
pub fn default_packages_root(home_dir: Option<&Path>) -> PathBuf {
    default_projects_root(home_dir).join("Packages")
}

pub fn expand_user_path(path: &Path, home_dir: Option<&Path>) -> Option<PathBuf> {
    let text = path.to_string_lossy();
    if text == "~" {
        return home_dir.map(Path::to_path_buf);
    }
    if let Some(rest) = text.strip_prefix("~/") {
        return home_dir.map(|home| home.join(rest));
    }
    Some(path.to_path_buf())
}

pub fn normalize_project_dir_input(path: &Path) -> Result<PathBuf, ProjectPathError> {
    if path.as_os_str().is_empty() {
        return Err(ProjectPathError::Empty);
    }
    if is_project_manifest_path(path) && !path.is_dir() {
        let parent = path.parent().ok_or(ProjectPathError::Invalid)?;
        if parent.as_os_str().is_empty() {
            return Err(ProjectPathError::Invalid);
        }
        return Ok(parent.to_path_buf());
    }
    Ok(path.to_path_buf())
}

pub fn validate_project_directory(project_dir: &Path) -> ProjectDirectoryStatus {
    if !project_dir.is_dir() {
        return ProjectDirectoryStatus::DirectoryMissing;
    }
    match find_project_manifest(project_dir) {
        Ok(manifest_path) => match ProjectManifest::load_from_path(&manifest_path) {
            Ok(_) => ProjectDirectoryStatus::Valid,
            Err(_) => ProjectDirectoryStatus::ManifestInvalid,
        },
        Err(ManifestError::NotFound(_)) => ProjectDirectoryStatus::ManifestMissing,
        Err(_) => ProjectDirectoryStatus::ManifestInvalid,
    }
}

pub fn prepend_recent_unique<T>(
    entries: &mut Vec<T>,
    entry: T,
    max_entries: usize,
    mut same: impl FnMut(&T, &T) -> bool,
) {
    entries.retain(|existing| !same(existing, &entry));
    entries.insert(0, entry);
    entries.truncate(max_entries);
}

pub fn dedupe_preserving_order<T, K: Ord>(
    entries: Vec<T>,
    max_entries: Option<usize>,
    mut key: impl FnMut(&T) -> K,
) -> Vec<T> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for entry in entries {
        if !seen.insert(key(&entry)) {
            continue;
        }
        out.push(entry);
        if max_entries.is_some_and(|limit| out.len() >= limit) {
            break;
        }
    }
    out
}

pub fn validate_project_name(name: &str) -> Result<(), InvalidProjectName> {
    if is_kebab_case(name) {
        Ok(())
    } else {
        Err(InvalidProjectName)
    }
}

/// Lowercase ASCII letters and digits, separated by single hyphens.
pub(crate) fn is_kebab_case(name: &str) -> bool {
    name.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectManifest {
    #[serde(default)]
    pub project: ProjectSection,

    #[serde(default)]
    pub engine: EngineSection,

    #[serde(default)]
    pub build: BuildSection,

    #[serde(default)]
    pub graphics: GraphicsSection,

    #[serde(default)]
    pub scripting: ScriptingSection,

    #[serde(default)]
    pub assets: AssetSection,

    #[serde(default)]
    pub bundle: BundleSection,

    #[serde(default)]
    pub native_plugins: HashMap<String, NativePluginDep>,

    #[serde(default)]
    pub packages: HashMap<String, RawPackageDep>,

    #[serde(default)]
    pub registry: Option<RegistryConfig>,

    /// `[plans.<name>]`: the game processes Play starts together.
    #[serde(default)]
    pub plans: BTreeMap<String, PlayPlan>,

    /// `[launch]`: launch values by key, packed into every build. Everything
    /// a process is started with is stronger.
    #[serde(default)]
    pub launch: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleSection {
    #[serde(default, rename = "native_library")]
    pub native_libraries: Vec<BundleNativeLibrary>,

    #[serde(default, rename = "resource")]
    pub resources: Vec<BundleResource>,

    #[serde(default)]
    pub macos: BundleMacosSection,

    #[serde(default)]
    pub ios: BundleIosSection,

    #[serde(default)]
    pub android: BundleAndroidSection,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleNativeLibrary {
    pub source: String,

    #[serde(default)]
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleResource {
    pub source: String,

    #[serde(default)]
    pub destination: Option<String>,

    #[serde(default)]
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleMacosSection {
    pub entitlements: Option<String>,

    #[serde(default)]
    pub info_plist: HashMap<String, toml::Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleIosSection {
    #[serde(default)]
    pub info_plist: HashMap<String, toml::Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleAndroidSection {
    /// `<uses-permission>` names the generated `AndroidManifest.xml` declares.
    #[serde(default)]
    pub permissions: Vec<String>,

    /// Fully qualified NativeActivity subclass used by the generated launcher.
    pub activity: Option<String>,

    /// Project-relative Java source files compiled into the generated app.
    #[serde(default)]
    pub java_sources: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawPackageDep {
    pub git: Option<String>,
    pub tag: Option<String>,
    pub branch: Option<String>,
    pub rev: Option<String>,
    pub path: Option<String>,
    pub registry: Option<bool>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryConfig {
    pub url: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSection {
    #[serde(skip, default = "default_project_name")]
    pub name: String,

    /// Stable save-data folder / browser storage key, decoupled from the
    /// `.acaprj` filename and project directory. Defaults to [`Self::name`]
    /// when omitted.
    #[serde(default)]
    pub save_name: Option<String>,

    #[serde(default = "default_version")]
    pub version: String,

    /// Runtime projects exclude authoring dependencies; tools explicitly host them.
    #[serde(default)]
    pub kind: ProjectKind,
}

impl ProjectSection {
    /// Save-data key for desktop saves, Play saves, and browser storage.
    pub fn effective_save_name(&self) -> &str {
        self.save_name.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectKind {
    #[default]
    Runtime,
    Tool,
}

impl Default for ProjectSection {
    fn default() -> Self {
        Self {
            name: default_project_name(),
            save_name: None,
            version: default_version(),
            kind: ProjectKind::Runtime,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineSection {
    #[serde(default = "default_version")]
    pub version: String,

    pub packages: EnginePackagesSection,
}

impl Default for EngineSection {
    fn default() -> Self {
        Self {
            version: default_version(),
            packages: EnginePackagesSection::default(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnginePackagesSection {
    #[serde(default)]
    pub enabled: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildSection {
    /// Project-relative path to the node file the runtime loads at boot
    /// (`<name>.acaprj`'s `[build].startup_world`): the CLI build packs it to
    /// `data/worlds/<name>.bin` and the runtime/editor resolve it as the
    /// startup node. The build target and AOT mode are per-invocation choices
    /// passed to `acacia build` as CLI flags, so they are intentionally not
    /// manifest keys; bare target triples belong to named host profiles.
    pub startup_world: Option<String>,

    /// Optional startup node used by dedicated-server builds. When absent,
    /// the server uses the project's startup_world.
    pub server_startup_world: Option<String>,

    /// `[build.host]`: named host profiles plus the optional profile used when
    /// `--host` is absent.
    #[serde(default)]
    pub host: BuildHostSection,

    /// `[build.release]`: knobs of the single release cargo profile and the
    /// release content-pack compression. Defaults reproduce the size-tuned
    /// shipping profile.
    #[serde(default)]
    pub release: BuildReleaseSection,

    /// `[build.features]`: runtime capability switches shared by the dev
    /// and release profiles, with profile-specific hot reload and tracing.
    #[serde(default)]
    pub features: BuildFeaturesSection,

    /// `[build.native.<id>]`: language-neutral project native build steps.
    #[serde(default, deserialize_with = "native_build::deserialize_native_steps")]
    pub native: BTreeMap<String, NativeBuildStep>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptingSection {
    /// Desktop release managed-runtime selector (`coreclr` | `nativeaot`).
    /// Unset (the common case) means the build's default, CoreCLR — NativeAOT is
    /// strictly opt-in. The value is validated and resolved by the build's
    /// managed-host resolver, not here, so an unknown value fails at build time
    /// naming the offender rather than parsing into a silent fallback.
    #[serde(default)]
    pub runtime: Option<String>,

    pub entry_assembly: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetSection {
    #[serde(default)]
    pub memory: AssetMemoryConfig,

    #[serde(default)]
    pub action_cache: Option<ActionCacheConfig>,

    #[serde(default)]
    pub import_cache_retry: ImportCacheRetry,

    #[serde(default)]
    pub keys: HashMap<String, AssetId>,

    #[serde(default)]
    pub labels: HashMap<String, Vec<AssetId>>,

    #[serde(default)]
    pub content_groups: HashMap<String, ContentGroupConfig>,
}

/// `[assets] import_cache_retry`: what an import does when a step that read
/// an asset's import cache fails, or a cached output fails to load.
///
/// Until release the engine does not raise format numbers when compiled
/// data changes shape, so a cache entry can hold bytes an older engine
/// wrote under the same action identity.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportCacheRetry {
    /// Clear the cache entries the failed step read and import their
    /// sources again, at most once per source.
    #[default]
    Once,
    /// Report the failure as it is, clearing nothing.
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionCacheConfig {
    pub endpoint: String,

    #[serde(default)]
    pub bearer_token_env: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetMemoryConfig {
    #[serde(default)]
    pub budget_mb: u32,

    #[serde(default = "default_unreferenced_pool_mb")]
    pub unreferenced_pool_mb: u32,
}

impl Default for AssetMemoryConfig {
    fn default() -> Self {
        Self {
            budget_mb: 0,
            unreferenced_pool_mb: default_unreferenced_pool_mb(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContentGroupConfig {
    #[serde(default)]
    pub labels: Vec<String>,

    #[serde(default)]
    pub always_loaded: bool,

    #[serde(default)]
    pub compression: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistenceSection {
    #[serde(default = "default_max_save_slots")]
    pub max_save_slots: u32,

    #[serde(default = "default_persistence_encryption")]
    pub encryption: String,

    #[serde(default = "default_persistence_integrity")]
    pub integrity: String,

    #[serde(default)]
    pub secret_key_env: Option<String>,
}

impl Default for PersistenceSection {
    fn default() -> Self {
        Self {
            max_save_slots: default_max_save_slots(),
            encryption: default_persistence_encryption(),
            integrity: default_persistence_integrity(),
            secret_key_env: None,
        }
    }
}

impl PersistenceSection {
    /// The environment variable that holds the save data's secret key, when
    /// the project names one.
    pub fn secret_key_env_name(&self) -> Option<&str> {
        self.secret_key_env
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }
}

fn default_project_name() -> String {
    "untitled".to_string()
}

fn default_version() -> String {
    "0.1.0".to_string()
}

fn default_unreferenced_pool_mb() -> u32 {
    256
}

fn default_max_save_slots() -> u32 {
    10
}

fn default_persistence_encryption() -> String {
    "none".to_string()
}

fn default_persistence_integrity() -> String {
    "none".to_string()
}

fn load_settings_file<T>(project_dir: &Path, relative_path: &str) -> Result<T, ManifestError>
where
    T: serde::de::DeserializeOwned + Default,
{
    let path = project_dir.join(relative_path);
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(err) => return Err(ManifestError::IO(err)),
    };
    toml::from_str(&content).map_err(|source| ManifestError::SettingsParse {
        path: path.display().to_string(),
        source,
    })
}

pub fn load_persistence_settings(project_dir: &Path) -> Result<PersistenceSection, ManifestError> {
    load_settings_file(project_dir, "settings/player/persistence.acaciadata")
}

impl ProjectManifest {
    pub fn from_toml(s: &str) -> Result<Self, ManifestError> {
        Self::from_toml_named(s, &default_project_name())
    }

    pub fn from_toml_named(s: &str, name: &str) -> Result<Self, ManifestError> {
        validate_project_name(name)?;
        let raw: toml::Value = toml::from_str(s)?;
        let has_packages = raw.get("engine").and_then(|engine| engine.get("packages")).is_some();
        if !has_packages {
            return Err(ManifestError::MissingEnginePackages);
        }
        if let Some(table) = raw.get("launch").and_then(toml::Value::as_table) {
            launch::check_launch_table(table)?;
        }
        let mut manifest: Self = raw.try_into()?;
        manifest.project.name = name.to_owned();
        if let Some(save_name) = manifest.project.save_name.as_deref() {
            validate_project_name(save_name).map_err(|source| ManifestError::InvalidSaveName {
                name: save_name.to_owned(),
                source,
            })?;
        }
        manifest.validate_bundle_paths()?;
        native_plugin_dep::validate_native_plugin_libraries(&manifest.native_plugins)?;
        manifest.validate_play_plans()?;
        manifest.resolve_engine_packages()?;
        Ok(manifest)
    }

    pub fn load_from_path(manifest_path: &Path) -> Result<Self, ManifestError> {
        let name = manifest_name_from_path(manifest_path)?;
        let content = std::fs::read_to_string(manifest_path)?;
        Self::from_toml_named(&content, &name)
    }

    pub fn load(project_dir: &Path) -> Result<Self, ManifestError> {
        let path = find_project_manifest(project_dir)?;
        Self::load_from_path(&path)
    }

    pub fn resolve_engine_packages(&self) -> Result<ResolvedEnginePackages, ManifestError> {
        Ok(resolve_engine_packages(
            self.engine.packages.enabled.iter().map(String::as_str),
        )?)
    }

    fn validate_play_plans(&self) -> Result<(), ManifestError> {
        for (name, plan) in &self.plans {
            validate_play_name(name).map_err(|source| ManifestError::InvalidPlayPlanName {
                plan: name.clone(),
                source,
            })?;
            plan.resolve().map_err(|source| ManifestError::InvalidPlayPlan {
                plan: name.clone(),
                source: Box::new(source),
            })?;
        }
        Ok(())
    }

    fn validate_bundle_paths(&mut self) -> Result<(), ManifestError> {
        for (index, source) in self.bundle.android.java_sources.iter().enumerate() {
            validate_bundle_path(format!("bundle.android.java_sources[{index}]"), source)?;
        }
        for (index, library) in self.bundle.native_libraries.iter().enumerate() {
            validate_bundle_path(format!("bundle.native_library[{index}].source"), &library.source)?;
        }

        for (index, resource) in self.bundle.resources.iter_mut().enumerate() {
            validate_bundle_path(format!("bundle.resource[{index}].source"), &resource.source)?;
            if resource.destination.is_none() {
                resource.destination = Some(
                    bundle_source_file_name(&resource.source)
                        .ok_or_else(|| ManifestError::InvalidBundlePath {
                            field: format!("bundle.resource[{index}].source"),
                            path: resource.source.clone(),
                            reason: "a source without destination must have a file name",
                        })?
                        .to_string(),
                );
            }
            if let Some(destination) = resource.destination.as_deref() {
                crate::bundle_staging::validate_resource_destination(destination).map_err(|_| {
                    ManifestError::InvalidBundlePath {
                        field: format!("bundle.resource[{index}].destination"),
                        path: destination.to_owned(),
                        reason: "destination must be relative without parent components",
                    }
                })?;
                validate_bundle_path(format!("bundle.resource[{index}].destination"), destination)?;
            }
        }

        Ok(())
    }
}

fn validate_bundle_path(field: String, value: &str) -> Result<(), ManifestError> {
    check_project_relative_path(value).map_err(|reason| ManifestError::InvalidBundlePath {
        field,
        path: value.to_string(),
        reason,
    })
}

/// The rule for a project-relative path in `<name>.acaprj`: relative on every
/// platform and never above the project root. The error is the reason.
pub(crate) fn check_project_relative_path(value: &str) -> Result<(), &'static str> {
    if value.is_empty() {
        return Err("path must not be empty");
    }

    let portable_path = value.replace('\\', "/");
    let path = Path::new(&portable_path);
    let has_windows_prefix = portable_path
        .as_bytes()
        .get(..2)
        .is_some_and(|prefix| prefix[0].is_ascii_alphabetic() && prefix[1] == b':');
    if path.is_absolute() || has_windows_prefix {
        return Err("path must be project-relative");
    }

    let mut depth = 0usize;
    for component in path.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth == 0 => return Err("path must stay inside the project root"),
            Component::ParentDir => depth -= 1,
            Component::RootDir | Component::Prefix(_) => return Err("path must be project-relative"),
        }
    }

    Ok(())
}

fn bundle_source_file_name(source: &str) -> Option<&str> {
    source
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty() && !matches!(*name, "." | ".."))
}

#[cfg(test)]
#[path = "tests/manifest/mod.rs"]
mod tests;
