use std::collections::HashMap;
use std::path::Path;

use acacia_core::AssetId;
use acacia_engine_packages::{resolve_engine_packages, EnginePackageError, ResolvedEnginePackages};
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("failed to parse acacia.toml: {0}")]
    Parse(#[from] toml::de::Error),

    #[error("I/O error reading manifest: {0}")]
    Io(#[from] std::io::Error),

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
pub struct ProjectManifest {
    #[serde(default)]
    pub project: ProjectSection,

    #[serde(default)]
    pub engine: EngineSection,

    #[serde(default)]
    pub build: BuildSection,

    #[serde(default)]
    pub audio: AudioSection,

    #[serde(default)]
    pub scripting: ScriptingSection,

    #[serde(default)]
    pub assets: AssetSection,

    #[serde(default)]
    pub editor: EditorSection,

    #[serde(default)]
    pub persistence: PersistenceSection,

    #[serde(default)]
    pub native_plugins: HashMap<String, NativePluginDep>,

    #[serde(default)]
    pub packages: HashMap<String, RawPackageDep>,

    #[serde(default)]
    pub registry: Option<RegistryConfig>,

    /// Project-wide ordered list of 2D sort layers. Default: `["Default", "UI"]`.
    #[serde(default)]
    pub sort_layers: SortLayersConfig,

    /// Project-wide 2D rendering knobs (`[rendering_2d]`).
    #[serde(default)]
    pub rendering_2d: Rendering2DConfig,
}

/// `[sort_layers]` table in `acacia.toml`. Maps the project's 2D sort layer
/// names to `u8` indices used by sprites and tilemaps.
///
/// The default (when missing or `order` is empty) is `["Default", "UI"]`,
/// matching the pinned 2D conventions.
#[derive(Debug, Default, Deserialize)]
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

/// `[rendering_2d]` table in `acacia.toml`. Project-wide 2D rendering knobs.
#[derive(Debug, Default, Deserialize)]
pub struct Rendering2DConfig {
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

impl Rendering2DConfig {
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
pub struct NativePluginDep {
    pub path: String,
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
pub struct RegistryConfig {
    pub url: String,
}

#[derive(Debug, Deserialize)]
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
    /// (`acacia.toml`'s `[build].startup_world`). The only `[build]` key the
    /// engine consumes: the CLI build packs it to `data/worlds/<name>.bin` and
    /// the runtime/editor resolve it as the startup node. Build target and
    /// AOT are per-invocation choices passed to `acacia build` as CLI flags,
    /// so they are intentionally not manifest keys.
    pub startup_world: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AudioSection {
    #[serde(default = "default_audio_backend")]
    pub backend: String,
}

impl Default for AudioSection {
    fn default() -> Self {
        Self {
            backend: default_audio_backend(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ScriptingSection {
    #[serde(default = "default_scripting_runtime")]
    pub runtime: String,

    pub entry_assembly: Option<String>,
}

impl Default for ScriptingSection {
    fn default() -> Self {
        Self {
            runtime: default_scripting_runtime(),
            entry_assembly: None,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct AssetSection {
    #[serde(default)]
    pub memory: AssetMemoryConfig,

    #[serde(default)]
    pub keys: HashMap<String, AssetId>,

    #[serde(default)]
    pub labels: HashMap<String, Vec<AssetId>>,

    #[serde(default)]
    pub content_groups: HashMap<String, ContentGroupConfig>,
}

#[derive(Debug, Deserialize)]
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
pub struct ContentGroupConfig {
    #[serde(default)]
    pub labels: Vec<String>,

    #[serde(default)]
    pub always_loaded: bool,

    #[serde(default)]
    pub compression: String,
}

#[derive(Debug, Deserialize)]
pub struct EditorSection {
    #[serde(default = "default_auto_save_interval")]
    pub auto_save_interval_seconds: u32,

    #[serde(default = "default_grid_size")]
    pub grid_size: u32,

    #[serde(default = "default_grid_spacing")]
    pub grid_spacing: f32,

    #[serde(default = "default_snap_translate")]
    pub snap_translate: f32,

    #[serde(default = "default_snap_rotate")]
    pub snap_rotate: f32,

    #[serde(default = "default_snap_scale")]
    pub snap_scale: f32,

    #[serde(default = "default_camera_distance")]
    pub camera_distance: f32,

    #[serde(default = "default_camera_fov_degrees")]
    pub camera_fov_degrees: f32,
}

impl Default for EditorSection {
    fn default() -> Self {
        Self {
            auto_save_interval_seconds: default_auto_save_interval(),
            grid_size: default_grid_size(),
            grid_spacing: default_grid_spacing(),
            snap_translate: default_snap_translate(),
            snap_rotate: default_snap_rotate(),
            snap_scale: default_snap_scale(),
            camera_distance: default_camera_distance(),
            camera_fov_degrees: default_camera_fov_degrees(),
        }
    }
}

#[derive(Debug, Deserialize)]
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

fn default_audio_backend() -> String {
    "builtin".to_string()
}

fn default_scripting_runtime() -> String {
    "coreclr".to_string()
}

fn default_unreferenced_pool_mb() -> u32 {
    256
}

fn default_auto_save_interval() -> u32 {
    60
}

fn default_grid_size() -> u32 {
    50
}

fn default_grid_spacing() -> f32 {
    1.0
}

fn default_snap_translate() -> f32 {
    0.5
}

fn default_snap_rotate() -> f32 {
    15.0
}

fn default_snap_scale() -> f32 {
    0.1
}

fn default_camera_distance() -> f32 {
    10.0
}

fn default_camera_fov_degrees() -> f32 {
    60.0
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
mod tests {
    use super::*;

    fn with_engine_packages(toml: &str) -> String {
        format!(
            r#"{toml}
[engine.packages]
enabled = []
"#
        )
    }

    fn parse_test_manifest(toml: &str) -> ProjectManifest {
        ProjectManifest::from_toml(&with_engine_packages(toml)).unwrap()
    }

    #[test]
    fn parse_minimal_manifest() {
        let toml = r#"
[engine]
version = "0.1.0"
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.engine.version, "0.1.0");
        assert_eq!(manifest.project.name, "untitled");
        assert_eq!(manifest.audio.backend, "builtin");
        assert_eq!(manifest.scripting.runtime, "coreclr");
        assert_eq!(manifest.persistence.max_save_slots, 10);
        assert_eq!(manifest.persistence.encryption, "none");
        assert_eq!(manifest.persistence.integrity, "none");
        assert_eq!(manifest.persistence.secret_key_env, None);
    }

    #[test]
    fn parse_full_manifest() {
        let toml = r#"
[project]
name = "my-game"
version = "1.0.0"

[engine]
version = "0.3.0"

[build]
startup_world = "assets/worlds/main.acacia"

[audio]
backend = "fmod"

[scripting]
runtime = "nativeaot"
entry_assembly = "GameAssembly"

[editor]
auto_save_interval_seconds = 120

[persistence]
max_save_slots = 12
encryption = "aes-256-gcm"
integrity = "hmac-sha256"
secret_key_env = "ACACIA_SAVE_KEY"
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.project.name, "my-game");
        assert_eq!(manifest.project.version, "1.0.0");
        assert_eq!(manifest.engine.version, "0.3.0");
        assert_eq!(
            manifest.build.startup_world.as_deref(),
            Some("assets/worlds/main.acacia")
        );
        assert_eq!(manifest.audio.backend, "fmod");
        assert_eq!(manifest.scripting.runtime, "nativeaot");
        assert_eq!(
            manifest.scripting.entry_assembly.as_deref(),
            Some("GameAssembly")
        );
        assert_eq!(manifest.editor.auto_save_interval_seconds, 120);
        assert_eq!(manifest.persistence.max_save_slots, 12);
        assert_eq!(manifest.persistence.encryption, "aes-256-gcm");
        assert_eq!(manifest.persistence.integrity, "hmac-sha256");
        assert_eq!(
            manifest.persistence.secret_key_env.as_deref(),
            Some("ACACIA_SAVE_KEY")
        );
    }

    #[test]
    fn missing_engine_packages_returns_error() {
        let result = ProjectManifest::from_toml("");
        assert!(matches!(
            result.unwrap_err(),
            ManifestError::MissingEnginePackages
        ));
    }

    #[test]
    fn malformed_toml_returns_error() {
        let result = ProjectManifest::from_toml("[invalid toml }{");
        assert!(result.is_err());
    }

    #[test]
    fn removed_build_keys_return_error() {
        let result = ProjectManifest::from_toml(&with_engine_packages(
            r#"
[build]
startup_world = "main.acacia"
targets = ["windows"]
"#,
        ));
        assert!(result.is_err());

        let result = ProjectManifest::from_toml(&with_engine_packages(
            r#"
[build]
startup_world = "main.acacia"
aot = false
"#,
        ));
        assert!(result.is_err());
    }

    #[test]
    fn startup_scene_returns_error() {
        let result = ProjectManifest::from_toml(&with_engine_packages(
            r#"
[build]
startup_scene = "main.acacia"
"#,
        ));
        assert!(result.is_err());
    }

    #[test]
    fn load_missing_file_returns_not_found() {
        let result = ProjectManifest::load(Path::new("/nonexistent/project"));
        assert!(matches!(result.unwrap_err(), ManifestError::NotFound(_)));
    }

    #[test]
    fn load_from_temp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let manifest_path = dir.path().join("acacia.toml");
        std::fs::write(
            &manifest_path,
            r#"
[project]
name = "test-project"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
        )
        .unwrap();

        let manifest = ProjectManifest::load(dir.path()).unwrap();
        assert_eq!(manifest.project.name, "test-project");
    }

    #[test]
    fn parse_empty_assets_uses_defaults() {
        let toml = r#"
[assets]
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.assets.memory.budget_mb, 0);
        assert_eq!(manifest.assets.memory.unreferenced_pool_mb, 256);
        assert!(manifest.assets.keys.is_empty());
        assert!(manifest.assets.labels.is_empty());
        assert!(manifest.assets.content_groups.is_empty());
    }

    #[test]
    fn parse_full_assets_config() {
        let toml = r#"
[assets.memory]
budget_mb = 1024
unreferenced_pool_mb = 128

[assets.keys]
player = "a1a2a3a4-b1b2-c1c2-d1d2-e1e2e3e4e5e6"

[assets.labels]
ui = ["a1a2a3a4-b1b2-c1c2-d1d2-e1e2e3e4e5e6"]

[assets.content_groups.core]
labels = ["ui", "common"]
always_loaded = true
compression = "lz4"
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.assets.memory.budget_mb, 1024);
        assert_eq!(manifest.assets.memory.unreferenced_pool_mb, 128);
        assert_eq!(manifest.assets.keys.len(), 1);
        assert!(manifest.assets.keys.contains_key("player"));
        assert_eq!(manifest.assets.labels.len(), 1);
        assert_eq!(manifest.assets.labels["ui"].len(), 1);
        let group = &manifest.assets.content_groups["core"];
        assert_eq!(group.labels, vec!["ui", "common"]);
        assert!(group.always_loaded);
        assert_eq!(group.compression, "lz4");
    }

    #[test]
    fn parse_assets_with_content_groups() {
        let toml = r#"
[assets.content_groups.level1]
labels = ["outdoor", "forest"]
always_loaded = false
compression = "zstd"

[assets.content_groups.level2]
labels = ["indoor", "castle"]
always_loaded = false
compression = "lz4"

[assets.content_groups.shared]
labels = ["common"]
always_loaded = true
compression = ""
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.assets.content_groups.len(), 3);

        let level1 = &manifest.assets.content_groups["level1"];
        assert_eq!(level1.labels, vec!["outdoor", "forest"]);
        assert!(!level1.always_loaded);
        assert_eq!(level1.compression, "zstd");

        let level2 = &manifest.assets.content_groups["level2"];
        assert_eq!(level2.labels, vec!["indoor", "castle"]);
        assert!(!level2.always_loaded);
        assert_eq!(level2.compression, "lz4");

        let shared = &manifest.assets.content_groups["shared"];
        assert_eq!(shared.labels, vec!["common"]);
        assert!(shared.always_loaded);
        assert_eq!(shared.compression, "");
    }

    #[test]
    fn parse_assets_keys_and_labels() {
        let id_a = "11111111-2222-3333-4444-555555555555";
        let id_b = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        let id_c = "12345678-1234-1234-1234-123456789abc";

        let toml = format!(
            r#"
[assets.keys]
player_model = "{id_a}"
enemy_model = "{id_b}"

[assets.labels]
characters = ["{id_a}", "{id_b}"]
world = ["{id_c}"]
"#
        );
        let manifest = parse_test_manifest(&toml);
        assert_eq!(manifest.assets.keys.len(), 2);
        assert!(manifest.assets.keys.contains_key("player_model"));
        assert!(manifest.assets.keys.contains_key("enemy_model"));

        assert_eq!(manifest.assets.labels.len(), 2);
        assert_eq!(manifest.assets.labels["characters"].len(), 2);
        assert_eq!(manifest.assets.labels["world"].len(), 1);

        let expected_a = AssetId::from_uuid(uuid::Uuid::parse_str(id_a).unwrap());
        assert_eq!(manifest.assets.keys["player_model"], expected_a);
    }

    #[test]
    fn parse_native_plugins() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[engine]
version = "0.1.0"

[build]
startup_world = "main.acacia"

[scripting]
runtime = "coreclr"
entry_assembly = "Acacia"

[native_plugins]
pathfinding = { path = "plugins/pathfinding" }
noise = { path = "plugins/noise" }
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.native_plugins.len(), 2);
        assert_eq!(
            manifest.native_plugins["pathfinding"].path,
            "plugins/pathfinding"
        );
        assert_eq!(manifest.native_plugins["noise"].path, "plugins/noise");
    }

    #[test]
    fn parse_absent_native_plugins_defaults_to_empty() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[engine]
version = "0.1.0"
"#;
        let manifest = parse_test_manifest(toml);
        assert!(manifest.native_plugins.is_empty());
    }

    #[test]
    fn package_dependency_fields_parse() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[packages]
pixel-fx = { git = "https://example.com/pixel-fx", tag = "v1.0.0" }
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(
            manifest.packages["pixel-fx"].git.as_deref(),
            Some("https://example.com/pixel-fx")
        );
        assert_eq!(manifest.packages["pixel-fx"].tag.as_deref(), Some("v1.0.0"));
    }

    #[test]
    fn package_dependency_unknown_field_fails() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[packages]
pixel-fx = { git = "https://example.com/pixel-fx", tage = "v1.0.0" }
"#;
        let result = ProjectManifest::from_toml(&with_engine_packages(toml));
        assert!(result.is_err());
    }

    #[test]
    fn sort_layers_default_when_absent() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.sort_layers.resolved(), vec!["Default", "UI"]);
    }

    #[test]
    fn sort_layers_default_when_empty_order() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[sort_layers]
order = []
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.sort_layers.resolved(), vec!["Default", "UI"]);
    }

    #[test]
    fn engine_package_dependencies_are_resolved() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[engine.packages]
enabled = ["acacia-ui"]
"#;
        let manifest = ProjectManifest::from_toml(toml).unwrap();
        let resolved = manifest.resolve_engine_packages().unwrap();
        assert!(resolved.contains("acacia-core"));
        assert!(!resolved.contains("acacia-editor"));
        assert!(resolved.contains("acacia-ui"));
        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(!resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-render3d"));
    }

    #[test]
    fn required_engine_package_cannot_be_listed() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[engine.packages]
enabled = ["acacia-core"]
"#;
        let result = ProjectManifest::from_toml(toml);
        assert!(matches!(
            result.unwrap_err(),
            ManifestError::EnginePackages(EnginePackageError::RequiredListed(_))
        ));
    }

    #[test]
    fn old_plugins_table_is_rejected() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[engine.packages]
enabled = ["acacia-render2d"]

[plugins]
groups = ["2D"]
"#;
        let result = ProjectManifest::from_toml(toml);
        assert!(matches!(result.unwrap_err(), ManifestError::PluginsRemoved));
    }

    #[test]
    fn unknown_engine_package_is_rejected() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[engine.packages]
enabled = ["does-not-exist"]
"#;
        let result = ProjectManifest::from_toml(toml);
        assert!(matches!(
            result.unwrap_err(),
            ManifestError::EnginePackages(EnginePackageError::Unknown(_))
        ));
    }

    #[test]
    fn sort_layers_user_provided_order_honored() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[sort_layers]
order = ["Background", "Default", "Foreground", "UI"]
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(
            manifest.sort_layers.resolved(),
            vec!["Background", "Default", "Foreground", "UI"]
        );
    }

    #[test]
    fn rendering_2d_defaults_when_table_absent() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"
"#;
        let manifest = parse_test_manifest(toml);
        assert!(manifest.rendering_2d.isometric_angle.is_none());
        assert!(manifest.rendering_2d.isometric_axis().is_none());
        assert!(manifest.rendering_2d.y_sort_scale.is_none());
    }

    #[test]
    fn rendering_2d_y_sort_scale_parses() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[rendering_2d]
y_sort_scale = 100.0
"#;
        let manifest = parse_test_manifest(toml);
        assert_eq!(manifest.rendering_2d.y_sort_scale, Some(100.0));
    }

    #[test]
    fn rendering_2d_angle_set_resolves_to_cos_sin() {
        let toml = r#"
[project]
name = "test"
version = "0.1.0"

[rendering_2d]
isometric_angle = 30.0
"#;
        let manifest = parse_test_manifest(toml);
        let axis = manifest.rendering_2d.isometric_axis().unwrap();
        let expected_cos = 30_f32.to_radians().cos();
        let expected_sin = 30_f32.to_radians().sin();
        assert!(
            (axis[0] - expected_cos).abs() < 1e-6,
            "cos mismatch: {} vs {}",
            axis[0],
            expected_cos
        );
        assert!(
            (axis[1] - expected_sin).abs() < 1e-6,
            "sin mismatch: {} vs {}",
            axis[1],
            expected_sin
        );
    }

    #[test]
    fn rendering_2d_angle_set_to_45_matches_legacy_proportional() {
        // The legacy formula `x + y` is proportional to the 45-degree
        // projection axis `(cos(45°), sin(45°))` with a scale factor of √2.
        // An `isometric_angle = 45.0` override produces an axis of
        // `(≈0.7071, ≈0.7071)`, which is the unit-length version of the
        // legacy `(1, 1)` axis. The difference in scale is intentional: the
        // user is switching to a "real" iso projection with unit magnitude.
        let cfg = Rendering2DConfig {
            isometric_angle: Some(45.0),
            y_sort_scale: None,
        };
        let axis = cfg.isometric_axis().unwrap();
        let expected = std::f32::consts::FRAC_1_SQRT_2; // 1 / sqrt(2) ≈ 0.7071
        assert!(
            (axis[0] - expected).abs() < 1e-6,
            "axis.x mismatch: {} vs {}",
            axis[0],
            expected
        );
        assert!(
            (axis[1] - expected).abs() < 1e-6,
            "axis.y mismatch: {} vs {}",
            axis[1],
            expected
        );
    }
}
