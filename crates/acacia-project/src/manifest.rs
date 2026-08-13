use std::collections::HashMap;
use std::path::Path;

use acacia_core::AssetId;
use acacia_engine_packages::{resolve_engine_packages, EnginePackageError, ResolvedEnginePackages};
use serde::Deserialize;

mod build_config;
mod graphics_config;
pub use build_config::{
    BuildFeaturesSection, BuildReleaseSection, Lto, OptLevel, PackCompression, StripMode,
    TracingLevel,
};
pub use graphics_config::{
    GraphicsDevicePreference, GraphicsSection, GraphicsSoftwareAdapterPolicy,
};

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("failed to parse acacia.toml: {0}")]
    Parse(#[from] toml::de::Error),

    #[error("I/O error reading manifest: {0}")]
    Io(#[from] std::io::Error),

    #[error("failed to parse settings file {path}: {source}")]
    SettingsParse {
        path: String,
        source: toml::de::Error,
    },

    #[error("acacia.toml not found in {0}")]
    NotFound(String),

    #[error("acacia.toml must declare [engine.packages]")]
    MissingEnginePackages,

    #[error("[plugins] has been removed; declare engine packages under [engine.packages]")]
    PluginsRemoved,

    #[error("{0}")]
    EnginePackages(#[from] EnginePackageError),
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
    pub native_plugins: HashMap<String, NativePluginDep>,

    #[serde(default)]
    pub packages: HashMap<String, RawPackageDep>,

    #[serde(default)]
    pub registry: Option<RegistryConfig>,
}

/// `settings/project/sort_layers.acaciadata`. Maps the project's 2D sort layer
/// names to `u8` indices used by sprites and tilemaps.
///
/// The default (when missing or `order` is empty) is `["Default", "UI"]`,
/// matching the pinned 2D conventions.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SortLayersConfig {
    /// Ordered list of layer names. Index `i` corresponds to `sort_layer = i`.
    pub order: Option<Vec<String>>,
}

impl SortLayersConfig {
    /// Resolve the effective layer list — user-provided `order` if non-empty,
    /// otherwise the project default `["Default", "UI"]`.
    pub fn resolved(&self) -> Vec<String> {
        match &self.order {
            Some(v) if !v.is_empty() => v.clone(),
            _ => vec!["Default".to_string(), "UI".to_string()],
        }
    }
}

/// `settings/project/rendering_2d.acaciadata`. Project-wide 2D rendering knobs.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderingConfig2D {
    /// When set, the projection axis used by `IsometricSort` becomes
    /// `(cos(angle), sin(angle))` with `angle` in degrees. When unset, the
    /// renderer falls back to the default `x + y` formula
    /// (`axis = (1, 1)`).
    pub isometric_angle: Option<f32>,
    /// When set, scales the world-space depth of `YSort`/`IsometricSort`
    /// entities before the renderer quantizes it to an `i16` draw order.
    /// Raise it when meaningful depth differences are smaller than one
    /// world unit (e.g. `100.0` for 100-pixels-per-unit maps). When unset,
    /// the renderer uses `1.0`.
    pub y_sort_scale: Option<f32>,
}

impl RenderingConfig2D {
    /// Compute the projection axis. Returns `None` when no override is
    /// configured, signalling "use the default `x + y` formula".
    pub fn isometric_axis(&self) -> Option<[f32; 2]> {
        self.isometric_angle.map(|deg| {
            let rad = deg.to_radians();
            [rad.cos(), rad.sin()]
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativePluginDep {
    pub path: String,
    pub importers: bool,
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
    #[serde(default = "default_project_name")]
    pub name: String,

    #[serde(default = "default_version")]
    pub version: String,
}

impl Default for ProjectSection {
    fn default() -> Self {
        Self {
            name: default_project_name(),
            version: default_version(),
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
    /// (`acacia.toml`'s `[build].startup_world`): the CLI build packs it to
    /// `data/worlds/<name>.bin` and the runtime/editor resolve it as the
    /// startup node. Build target and AOT are per-invocation choices passed
    /// to `acacia build` as CLI flags, so they are intentionally not
    /// manifest keys.
    pub startup_world: Option<String>,

    /// `[build.release]`: knobs of the single release cargo profile and the
    /// release content-pack compression. Defaults reproduce the size-tuned
    /// shipping profile.
    #[serde(default)]
    pub release: BuildReleaseSection,

    /// `[build.features]`: forward-declared runtime capability knobs for
    /// size gating. Parsed and validated; consumers land with the
    /// size-gating build steps.
    #[serde(default)]
    pub features: BuildFeaturesSection,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptingSection {
    /// Desktop release/dist managed-runtime selector (`coreclr` | `nativeaot`).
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
    pub keys: HashMap<String, AssetId>,

    #[serde(default)]
    pub labels: HashMap<String, Vec<AssetId>>,

    #[serde(default)]
    pub content_groups: HashMap<String, ContentGroupConfig>,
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
        Err(err) => return Err(ManifestError::Io(err)),
    };
    toml::from_str(&content).map_err(|source| ManifestError::SettingsParse {
        path: path.display().to_string(),
        source,
    })
}

pub fn load_persistence_settings(project_dir: &Path) -> Result<PersistenceSection, ManifestError> {
    load_settings_file(project_dir, "settings/player/persistence.acaciadata")
}

pub fn load_rendering_2d_settings(project_dir: &Path) -> Result<RenderingConfig2D, ManifestError> {
    load_settings_file(project_dir, "settings/project/rendering_2d.acaciadata")
}

pub fn load_sort_layers_settings(project_dir: &Path) -> Result<SortLayersConfig, ManifestError> {
    load_settings_file(project_dir, "settings/project/sort_layers.acaciadata")
}

impl ProjectManifest {
    pub fn from_toml(s: &str) -> Result<Self, ManifestError> {
        let raw: toml::Value = toml::from_str(s)?;
        if raw.get("plugins").is_some() {
            return Err(ManifestError::PluginsRemoved);
        }
        let has_packages = raw
            .get("engine")
            .and_then(|engine| engine.get("packages"))
            .is_some();
        if !has_packages {
            return Err(ManifestError::MissingEnginePackages);
        }
        let manifest: Self = raw.try_into()?;
        manifest.resolve_engine_packages()?;
        Ok(manifest)
    }

    pub fn load(project_dir: &Path) -> Result<Self, ManifestError> {
        let path = project_dir.join("acacia.toml");
        if !path.exists() {
            return Err(ManifestError::NotFound(project_dir.display().to_string()));
        }
        let content = std::fs::read_to_string(&path)?;
        Self::from_toml(&content)
    }

    pub fn resolve_engine_packages(&self) -> Result<ResolvedEnginePackages, ManifestError> {
        Ok(resolve_engine_packages(
            self.engine.packages.enabled.iter().map(String::as_str),
        )?)
    }
}

#[cfg(test)]
mod tests;
