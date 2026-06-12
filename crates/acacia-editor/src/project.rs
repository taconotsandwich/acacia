use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_asset::{
    registry::{AssetRegistry, RegistryEntry},
    AssetKey, ImportManifest, PlatformProfile,
};
use acacia_core::AssetId;
use acacia_import::audio_importer::AudioImportSettings;
use acacia_import::sprite_settings::SpriteImportSettings;
use acacia_import::{compute_input_fingerprint, ImportOptions, ImportOutcome, ImporterRegistry};
use acacia_node::{read_node_file, write_node_file, NodeFile};
use acacia_project::{manifest::ProjectManifest, scaffold};
use serde::Deserialize;

/// Which scaffold variant a New Project request should emit. Re-exported from
/// `acacia_project` so the editor shell can select a template without taking a
/// direct dependency on `acacia-project`.
pub use acacia_project::scaffold::Template as ProjectTemplate;

use crate::data_fields::{DataAssetManifest, DataFieldDescriptor, DataTypeSchema};
use crate::import_fields::{
    import_fields_for_extension, import_kind_for_extension, ImportFieldDescriptor, ImportKind,
    ImportSection,
};
use crate::material_fields::{is_material_type, material_fields, MaterialFieldDescriptor};
use crate::state::{
    asset_type_for_field, editor_kind_for_field, format_component_toml,
    parse_component_field_value, AssetEntry, AssetLifecycleState, ConsoleLevel, EditorState,
    InspectorField, SceneNode, ScriptBehaviorEntry,
};

const EDITOR_SCRIPT_OUTPUT_DIR: &str = "build/editor/debug/scripts-native";
const BEHAVIOR_MANIFEST_FILE: &str = "behavior_manifest.json";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedProjectAssetOutput {
    pub asset_id: String,
    pub path: String,
    pub type_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedProjectInfo {
    pub name: String,
    pub project_dir: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetFilesystemOperation {
    pub label: String,
    project_dir: PathBuf,
    before_registry_toml: String,
    after_registry_toml: String,
    moves: Vec<AssetFileMove>,
    /// In-place file rewrites snapshotted with their before/after bytes. Used by
    /// `set_asset_field` to journal a material source edit; empty for the
    /// move/rename/delete operations, which mutate the registry and file paths
    /// instead. On undo the `before` bytes are restored; on redo the `after`
    /// bytes are reapplied. Each rewritten asset is reimported afterwards.
    rewrites: Vec<AssetFileRewrite>,
}

/// An in-place rewrite of a single asset file, capturing the bytes before and
/// after the edit so undo/redo can restore either state exactly.
///
/// The rewritten `file` is either a material `.acaciadata` source (edited in
/// place) or an import-settings sidecar (`.spriteimport` / `.audioimport`) that
/// sits *next to* the source. `reimport_file` names the file whose importer must
/// re-run after the rewrite — equal to `file` for materials, but the *source*
/// asset for sidecars, since the importer keys off the source, not the sidecar.
#[derive(Clone, Debug, Eq, PartialEq)]
struct AssetFileRewrite {
    /// Absolute path to the rewritten file (source or sidecar).
    file: PathBuf,
    /// Absolute path to reimport after the rewrite (the source asset).
    reimport_file: PathBuf,
    /// The asset id whose source this file is, so undo/redo can reimport it.
    asset_id: AssetId,
    /// Whether the rewrite *created* `file` (it did not exist before). On undo a
    /// created file is deleted rather than restored to its (empty) prior bytes,
    /// so undoing the very first sidecar edit leaves no stray sidecar behind.
    created: bool,
    before_bytes: Vec<u8>,
    after_bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectImportOptions {
    pub force: bool,
    pub importer_id: Option<String>,
}

impl ProjectImportOptions {
    pub fn new(force: bool) -> Self {
        Self {
            force,
            importer_id: None,
        }
    }

    pub fn with_importer(mut self, importer_id: impl Into<String>) -> Self {
        self.importer_id = Some(importer_id.into());
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectImportOutcome {
    pub asset_id: AssetId,
    pub importer_id: String,
    pub source_path: String,
    pub skipped: bool,
}

#[derive(Debug, Deserialize)]
struct BehaviorManifestFile {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    behaviors: Vec<BehaviorManifestEntry>,
}

#[derive(Debug, Deserialize)]
struct BehaviorManifestEntry {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(rename = "callbackMask")]
    callback_mask: u8,
}

impl AssetFilesystemOperation {
    pub fn has_effect(&self) -> bool {
        self.before_registry_toml != self.after_registry_toml
            || !self.moves.is_empty()
            || self
                .rewrites
                .iter()
                .any(|rewrite| rewrite.before_bytes != rewrite.after_bytes)
    }

    pub fn undo(&self) -> Result<(), EditorProjectError> {
        apply_asset_file_moves(
            self.moves
                .iter()
                .rev()
                .cloned()
                .map(AssetFileMove::reversed),
        )?;
        std::fs::write(
            self.project_dir.join("assets.registry"),
            &self.before_registry_toml,
        )?;
        for rewrite in &self.rewrites {
            if rewrite.created {
                // The edit created this file (a fresh sidecar). Undo removes it
                // rather than leaving an empty file, restoring the "no sidecar"
                // state exactly.
                if rewrite.file.exists() {
                    std::fs::remove_file(&rewrite.file)?;
                }
            } else {
                write_project_file_atomically(&rewrite.file, &rewrite.before_bytes)?;
            }
            self.reimport_rewritten(rewrite)?;
        }
        Ok(())
    }

    pub fn redo(&self) -> Result<(), EditorProjectError> {
        apply_asset_file_moves(self.moves.iter().cloned())?;
        std::fs::write(
            self.project_dir.join("assets.registry"),
            &self.after_registry_toml,
        )?;
        for rewrite in &self.rewrites {
            write_project_file_atomically(&rewrite.file, &rewrite.after_bytes)?;
            self.reimport_rewritten(rewrite)?;
        }
        Ok(())
    }

    /// Reimport the source asset behind a rewritten file so a running viewport
    /// observes the restored/reapplied bytes. For a sidecar rewrite this is the
    /// *source* asset (the importer keys off the source, not the sidecar).
    /// Best-effort: an import failure (e.g. the asset has no importer) is not
    /// fatal to the undo/redo itself.
    fn reimport_rewritten(&self, rewrite: &AssetFileRewrite) -> Result<(), EditorProjectError> {
        let _ = rewrite.asset_id;
        let _ = import_project_file(
            &self.project_dir,
            &rewrite.reimport_file,
            ProjectImportOptions::new(true),
        );
        Ok(())
    }
}

/// An undoable in-place rewrite of a single `ProjectSettings/<key>.acaciadata`
/// file. Parallel to [`AssetFileRewrite`] but with no registry or reimport:
/// settings files are plain TOML the runtime loads per provider, so undo/redo
/// only restore the file bytes (or delete a file the edit created). The `label`
/// matches the engine command-history entry [`EditorState::record_settings_edit`]
/// stamped, so the service journal fires this in lockstep with `state.undo()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsFileRewrite {
    pub label: String,
    /// Absolute path to the rewritten `.acaciadata` file.
    file: PathBuf,
    /// Whether the edit *created* `file` (it did not exist before). On undo a
    /// created file is deleted rather than restored to empty bytes, mirroring the
    /// sidecar `created` semantics.
    created: bool,
    before_bytes: Vec<u8>,
    after_bytes: Vec<u8>,
}

impl SettingsFileRewrite {
    pub fn has_effect(&self) -> bool {
        self.before_bytes != self.after_bytes
    }

    pub fn undo(&self) -> Result<(), EditorProjectError> {
        if self.created {
            if self.file.exists() {
                std::fs::remove_file(&self.file)?;
            }
        } else {
            write_project_file_atomically(&self.file, &self.before_bytes)?;
        }
        Ok(())
    }

    pub fn redo(&self) -> Result<(), EditorProjectError> {
        write_project_file_atomically(&self.file, &self.after_bytes)?;
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AssetFileMove {
    from: PathBuf,
    to: PathBuf,
}

impl AssetFileMove {
    fn reversed(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EditorProjectError {
    #[error("project path is empty")]
    EmptyPath,

    #[error("project path '{0}' must be a folder or acacia.toml")]
    InvalidPath(String),

    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Project(#[from] acacia_project::scaffold::ProjectError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    AssetRegistry(#[from] acacia_asset::error::AssetRegistryError),

    #[error(transparent)]
    State(#[from] crate::state::EditorStateError),

    #[error("no project is open")]
    NoOpenProject,

    #[error("project has no editable startup world")]
    NoStartupScene,

    #[error("project-relative path '{0}' must stay inside the project")]
    InvalidProjectRelativePath(String),

    #[error("asset id '{0}' was not found")]
    AssetNotFound(String),

    #[error("asset path is empty")]
    EmptyAssetPath,

    #[error("asset path '{0}' must stay inside the project")]
    InvalidAssetPath(String),

    #[error("asset path already exists: {0}")]
    AssetPathExists(String),

    #[error("invalid script name '{0}'")]
    InvalidScriptName(String),

    #[error("unsupported primitive shape '{0}' (expected cube, sphere, plane, or capsule)")]
    UnsupportedPrimitive(String),

    #[error("invalid asset name '{0}'")]
    InvalidAssetName(String),

    #[error("asset '{0}' is not an editable material")]
    NotEditableMaterial(String),

    #[error("asset '{0}' is not an editable data asset; run Build Scripts to harvest its schema")]
    NotEditableDataAsset(String),

    #[error("unknown data type '{0}'; run Build Scripts to harvest its schema")]
    UnknownDataType(String),

    #[error("unknown data field '{field}' for data type '{data_type}'")]
    UnknownDataField { data_type: String, field: String },

    #[error("invalid value for data field '{field}': {message}")]
    InvalidDataFieldValue { field: String, message: String },

    #[error("asset '{0}' has no editable fields")]
    NotEditableAsset(String),

    #[error("unknown material field '{field}' for material type '{material_type}'")]
    UnknownMaterialField {
        material_type: String,
        field: String,
    },

    #[error("invalid value for material field '{field}': {message}")]
    InvalidMaterialFieldValue { field: String, message: String },

    #[error("unknown import field '{field}' for sidecar '.{import_kind}'")]
    UnknownImportField { import_kind: String, field: String },

    #[error("invalid value for import field '{field}': {message}")]
    InvalidImportFieldValue { field: String, message: String },

    #[error("setting field key '{0}' is not '<category>/<field>'")]
    InvalidSettingFieldKey(String),

    #[error("unknown settings category '{0}'")]
    UnknownSettingsCategory(String),

    #[error("unknown settings field '{field}' for category '{category}'")]
    UnknownSettingsField { category: String, field: String },

    #[error("invalid value for settings field '{field}': {message}")]
    InvalidSettingsFieldValue { field: String, message: String },

    #[error("script file already exists: {0}")]
    ScriptExists(String),

    #[error(
        "Acacia.Engine.dll was not found; set ACACIA_ENGINE_DIR or build dotnet/Acacia/Engine"
    )]
    EnginePathsUnavailable,

    #[error("dotnet build failed: {0}")]
    DotnetBuildFailed(String),

    #[error("script build was cancelled")]
    BuildCancelled,

    #[error("Acacia.FieldScanner failed: {0}")]
    FieldScannerFailed(String),

    #[error("Acacia.FieldScanner project was not found: {0}")]
    FieldScannerUnavailable(String),

    #[error("compiled script manifest was not found: {0}")]
    BehaviorManifestUnavailable(String),

    #[error("compiled script manifest is invalid: {0}")]
    BehaviorManifestInvalid(String),

    #[error("failed to run dotnet build: {0}")]
    DotnetUnavailable(String),

    #[error("failed to encode asset: {0}")]
    AssetEncodeFailed(String),

    #[error("player build failed: {0}")]
    PlayerBuildFailed(String),

    #[error("failed to launch the player build: {0}")]
    PlayerBuildUnavailable(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Options for a player (game) build, mapped onto the `acacia build` CLI flags.
#[derive(Debug, Clone)]
pub struct PlayerBuildOptions {
    /// Build profile: `dev` or `release`.
    pub profile: String,
    /// Target platform (e.g. `linux`, `windows`, `web`); `None` builds for host.
    pub target: Option<String>,
    /// Build a headless / server target.
    pub headless: bool,
}

impl Default for PlayerBuildOptions {
    fn default() -> Self {
        Self {
            profile: "dev".to_string(),
            target: None,
            headless: false,
        }
    }
}

/// Build the `acacia build` argument vector for `project_dir`. Split out from the
/// subprocess launch so the flag wiring is unit-testable without spawning a
/// (multi-minute) native build.
pub fn player_build_args(project_dir: &str, options: &PlayerBuildOptions) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "--project".to_string(),
        project_dir.to_string(),
        "--profile".to_string(),
        options.profile.clone(),
    ];
    if let Some(target) = &options.target {
        args.push("--target".to_string());
        args.push(target.clone());
    }
    if options.headless {
        args.push("--headless".to_string());
    }
    args
}

pub fn open_project_into_state(
    state: &mut EditorState,
    path: impl AsRef<Path>,
) -> Result<LoadedProjectInfo, EditorProjectError> {
    let project_dir = normalize_project_dir(path.as_ref())?;
    let manifest = ProjectManifest::load(&project_dir)?;
    let project_name = manifest.project.name.clone();
    let loaded_scene = load_startup_scene(&project_dir, &manifest)?;
    let assets = load_asset_registry(&project_dir)?;
    let script_behaviors = load_script_behavior_manifest(&project_dir);
    let viewport_status = loaded_scene
        .as_ref()
        .map(|scene| format!("Loaded startup world: {}", scene.node_file.header.name))
        .unwrap_or_else(|| "Project has no startup world.".to_string());

    state.set_project(
        manifest.project.name,
        project_dir.display().to_string(),
        viewport_status,
    );
    if let Some(scene) = loaded_scene {
        state.set_scene_document(scene.relative_path, &scene.node_file.header);
        state.set_scene_nodes(scene_nodes_from_file(scene.node_file));
    } else {
        state.set_scene_nodes(Vec::new());
    }
    let project_has_scripts = assets.iter().any(|asset| asset.kind == "Script");
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    match script_behaviors {
        Ok(behaviors) => state.set_script_behavior_manifest(behaviors, None),
        Err(err) => {
            // Keep the picker's "discovery unavailable" messaging regardless of
            // severity, but choose the console level by how actionable the
            // situation is: a never-built project is not a fault.
            let message = err.to_string();
            state.set_script_behavior_manifest(Vec::new(), Some(message.clone()));
            match script_manifest_console_level(project_has_scripts, &err) {
                ConsoleLevel::Info => state.report_info(
                    "no scripts in project; the script manifest will be generated by \
                     Build Scripts after you add .cs files",
                    "scripting",
                ),
                ConsoleLevel::Warn => state.report_warn(message, "scripting"),
                ConsoleLevel::Error => state.report_error(message, "scripting"),
            }
        }
    }
    Ok(LoadedProjectInfo {
        name: project_name,
        project_dir,
    })
}

fn load_script_behavior_manifest(
    project_dir: &Path,
) -> Result<Vec<ScriptBehaviorEntry>, EditorProjectError> {
    let manifest_path = project_dir
        .join(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(BEHAVIOR_MANIFEST_FILE);
    if !manifest_path.exists() {
        return Err(EditorProjectError::BehaviorManifestUnavailable(format!(
            "{}; run Build Scripts to generate compiled script discovery",
            manifest_path.display()
        )));
    }

    let text = std::fs::read_to_string(&manifest_path)?;
    let parsed: BehaviorManifestFile = serde_json::from_str(&text).map_err(|err| {
        EditorProjectError::BehaviorManifestInvalid(format!("{}: {err}", manifest_path.display()))
    })?;
    if parsed.schema_version != 1 {
        return Err(EditorProjectError::BehaviorManifestInvalid(format!(
            "{}: unsupported schema version {}",
            manifest_path.display(),
            parsed.schema_version
        )));
    }

    let mut behaviors = parsed
        .behaviors
        .into_iter()
        .map(|entry| ScriptBehaviorEntry {
            full_name: entry.full_name,
            simple_name: entry.name,
            type_id: entry.type_id,
            callback_mask: entry.callback_mask,
        })
        .collect::<Vec<_>>();
    behaviors.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then_with(|| a.type_id.cmp(&b.type_id))
    });
    behaviors.dedup_by(|a, b| a.full_name == b.full_name);
    Ok(behaviors)
}

/// Decide how loudly to report a failed script-behavior-manifest load when
/// opening a project. A missing manifest is the normal state of a project that
/// has never run Build Scripts, so it should not surface as an error:
///
/// - No `Script` assets at all: the manifest is expected to be absent and there
///   is nothing for the user to do yet, so report at `Info`.
/// - `Script` assets exist but the manifest is missing: actionable but not a
///   fault, so report at `Warn` ("run Build Scripts").
/// - Any other failure (invalid manifest, IO error): a real problem, `Error`.
fn script_manifest_console_level(
    project_has_scripts: bool,
    err: &EditorProjectError,
) -> ConsoleLevel {
    match err {
        EditorProjectError::BehaviorManifestUnavailable(_) => {
            if project_has_scripts {
                ConsoleLevel::Warn
            } else {
                ConsoleLevel::Info
            }
        }
        _ => ConsoleLevel::Error,
    }
}

pub fn save_project_scene_from_state(state: &EditorState) -> Result<(), EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }

    let Some(scene_path) = state.scene_document_path() else {
        return Err(EditorProjectError::NoStartupScene);
    };

    let (_, scene_file) =
        writable_project_relative_file(Path::new(state.project_path()), scene_path)?;
    let node_file = state.to_node_file()?;
    write_node_file(&scene_file, &node_file)?;
    Ok(())
}

pub fn refresh_project_assets(state: &mut EditorState) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Full)?;
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    state.report_info("Asset registry refreshed.", "assets");
    Ok(())
}

pub fn register_project_asset(
    state: &mut EditorState,
    path: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    registry.register(&relative_path);
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Registered asset {relative_path}"), "assets");
    Ok(())
}

pub fn register_managed_project_asset(
    state: &mut EditorState,
    asset_id: &str,
    path: &str,
    type_name: &str,
) -> Result<(), EditorProjectError> {
    register_managed_project_assets(
        state,
        &[ManagedProjectAssetOutput {
            asset_id: asset_id.to_string(),
            path: path.to_string(),
            type_name: type_name.to_string(),
        }],
    )
}

pub fn register_managed_project_assets(
    state: &mut EditorState,
    outputs: &[ManagedProjectAssetOutput],
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    let mut registered_paths = Vec::new();
    for output in outputs {
        let relative_path = normalize_asset_path(&output.path)?;
        let id = parse_asset_id(&output.asset_id)?;
        let key = AssetKey::project(&relative_path).map_err(|err| {
            EditorProjectError::AssetRegistry(acacia_asset::AssetRegistryError::InvalidAssetKey(
                err.to_string(),
            ))
        })?;
        registry.register_with_id_key_and_type(id, &relative_path, key, &output.type_name)?;
        registered_paths.push(relative_path);
    }

    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(
        format!("Registered managed assets {}", registered_paths.join(", ")),
        "assets",
    );
    Ok(())
}

pub fn get_project_asset_by_path(
    state: &EditorState,
    path: &str,
) -> Result<Option<AssetEntry>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let import_manifest = read_import_manifest(&project_dir)?;
    let data_manifest = load_data_asset_manifest(&project_dir);
    Ok(registry
        .lookup_by_path(&relative_path)
        .cloned()
        .map(|entry| {
            asset_entry_from_registry_entry(
                &project_dir,
                &entry,
                &import_manifest,
                &data_manifest,
                AssetLifecycleScan::Fast,
            )
        })
        .transpose()?)
}

pub fn rename_project_asset(
    state: &mut EditorState,
    asset_id: &str,
    new_name: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let new_name = normalize_asset_file_name(new_name)?;
    let target_path = Path::new(&entry.path)
        .parent()
        .and_then(Path::to_str)
        .filter(|parent| !parent.is_empty())
        .map(|parent| format!("{}/{}", parent.replace('\\', "/"), new_name))
        .unwrap_or(new_name);
    move_project_asset(state, asset_id, &target_path)
}

pub fn rename_project_asset_journaled(
    state: &mut EditorState,
    asset_id: &str,
    new_name: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let new_name = normalize_asset_file_name(new_name)?;
    let target_path = Path::new(&entry.path)
        .parent()
        .and_then(Path::to_str)
        .filter(|parent| !parent.is_empty())
        .map(|parent| format!("{}/{}", parent.replace('\\', "/"), new_name))
        .unwrap_or(new_name);
    move_project_asset_journaled(state, asset_id, &target_path)
}

pub fn move_project_asset(
    state: &mut EditorState,
    asset_id: &str,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let Some(index) = entries.iter().position(|entry| entry.id == id) else {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    };
    let source_path = entries[index].path.clone();
    let source_file_path = source_path_from_registry_path(&source_path);
    let target_path = normalize_asset_path(target_path)?;
    if source_file_path == target_path {
        state.report_info(format!("Asset already at {target_path}"), "assets");
        return Ok(());
    }

    retarget_same_source_asset_entries(&mut entries, &source_file_path, &target_path)?;
    let (_, source_file) = existing_project_relative_file(&project_dir, &source_file_path)?;
    let (_, target_file) = writable_project_relative_file(&project_dir, &target_path)?;
    if target_file.exists() {
        return Err(EditorProjectError::AssetPathExists(target_path));
    }
    if let Some(parent) = target_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(&source_file, &target_file)?;

    let registry = registry_from_entries(entries)?;
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Moved asset to {target_path}"), "assets");
    Ok(())
}

pub fn move_project_asset_journaled(
    state: &mut EditorState,
    asset_id: &str,
    target_path: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let before_registry_toml = registry.to_toml()?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let Some(index) = entries.iter().position(|entry| entry.id == id) else {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    };
    let source_path = entries[index].path.clone();
    let source_file_path = source_path_from_registry_path(&source_path);
    let target_path = normalize_asset_path(target_path)?;
    if source_file_path == target_path {
        state.report_info(format!("Asset already at {target_path}"), "assets");
        return Ok(AssetFilesystemOperation {
            label: format!("Move asset {source_file_path}"),
            project_dir,
            before_registry_toml: before_registry_toml.clone(),
            after_registry_toml: before_registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    retarget_same_source_asset_entries(&mut entries, &source_file_path, &target_path)?;
    let (_, source_file) = existing_project_relative_file(&project_dir, &source_file_path)?;
    let (_, target_file) = writable_project_relative_file(&project_dir, &target_path)?;
    if target_file.exists() {
        return Err(EditorProjectError::AssetPathExists(target_path));
    }
    let file_move = AssetFileMove {
        from: source_file.clone(),
        to: target_file.clone(),
    };
    apply_asset_file_moves([file_move.clone()])?;

    let after_registry = registry_from_entries(entries)?;
    let after_registry_toml = after_registry.to_toml()?;
    write_asset_registry(&registry_path, &after_registry)?;
    state.replace_assets_undoable(
        format!("Move asset {source_file_path}"),
        asset_entries_from_registry(&project_dir, &after_registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Moved asset to {target_path}"), "assets");

    Ok(AssetFilesystemOperation {
        label: format!("Move asset {source_file_path}"),
        project_dir,
        before_registry_toml,
        after_registry_toml,
        moves: vec![file_move],
        rewrites: Vec::new(),
    })
}

pub fn set_project_asset_labels(
    state: &mut EditorState,
    asset_id: &str,
    labels: Vec<String>,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    };
    entry.labels = normalize_asset_labels(labels);
    let registry = registry_from_entries(entries)?;
    write_asset_registry(&registry_path, &registry)?;
    state.replace_assets_undoable(
        format!("Set labels for asset {asset_id}"),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Updated labels for asset {asset_id}"), "assets");
    Ok(())
}

/// Edit one project-settings field and journal the file rewrite for undo/redo.
///
/// `field_key` is the qualified inspector key the settings rows report:
/// `<category>/<field>` (e.g. `player/default_width`), optionally suffixed `[i]`
/// for an indexed CSV slot (e.g. `layers/layer_names[3]`). The category resolves
/// the `ProjectSettings/<category>.acaciadata` file and the schema; the schema's
/// [`SettingsFieldDef`](acacia_app::SettingsFieldDef) drives validation and
/// numeric clamping. The TOML is rewritten in place via `toml_edit` so unrelated
/// keys, comments, and ordering survive, written atomically, and the file (and
/// `ProjectSettings/` dir) is created if absent. The edit records a command in
/// the engine history (label-matched to the returned [`SettingsFileRewrite`]) so
/// `EditorService::undo` reaches the file journal in order.
pub fn set_project_setting_journaled(
    state: &mut EditorState,
    field_key: &str,
    value: &str,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    use crate::settings_fields::{
        indexed_csv_len, normalize_scalar_value, parse_indexed_field_key, parse_qualified_field_key,
    };

    let project_dir = open_project_dir_from_state(state)?;

    let (category_key, field_part) = parse_qualified_field_key(field_key)
        .ok_or_else(|| EditorProjectError::InvalidSettingFieldKey(field_key.to_string()))?;

    // Resolve the category schema from the injected list. Cloning the field def
    // releases the immutable borrow on `state` so the recorder can borrow it
    // mutably below.
    let category = state
        .settings_categories()
        .iter()
        .find(|category| category.key == category_key)
        .ok_or_else(|| EditorProjectError::UnknownSettingsCategory(category_key.to_string()))?;

    // The base field key (without any `[i]` index) keys the schema lookup.
    let (base_field_key, slot_index) = match parse_indexed_field_key(field_part) {
        Some((base, index)) => (base.to_string(), Some(index)),
        None => (field_part.to_string(), None),
    };

    let field_def = category
        .schema
        .sections
        .iter()
        .flat_map(|section| &section.fields)
        .find(|field| field.key == base_field_key)
        .cloned()
        .ok_or_else(|| EditorProjectError::UnknownSettingsField {
            category: category_key.to_string(),
            field: base_field_key.clone(),
        })?;

    let category_key = category_key.to_string();
    let indexed_len = slot_index.and_then(|_| indexed_csv_len(&category_key, &base_field_key));

    let settings_path = project_dir
        .join("ProjectSettings")
        .join(format!("{category_key}.acaciadata"));
    let (before_bytes, created) = match std::fs::read(&settings_path) {
        Ok(bytes) => (bytes, false),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Vec::new(), true),
        Err(err) => return Err(EditorProjectError::Io(err)),
    };
    let before_text = String::from_utf8(before_bytes.clone()).map_err(|_| {
        EditorProjectError::InvalidSettingsFieldValue {
            field: base_field_key.clone(),
            message: "existing settings file is not valid UTF-8".to_string(),
        }
    })?;
    let mut document = before_text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| EditorProjectError::InvalidSettingsFieldValue {
            field: base_field_key.clone(),
            message: format!("existing settings file is not valid TOML: {err}"),
        })?;

    match (slot_index, indexed_len) {
        (Some(index), Some(len)) => {
            // Indexed CSV slot: read the current comma-separated value, splice the
            // new token into slot `index`, and rejoin into exactly `len` tokens so
            // the fixed-size array stays the right shape. Slot tokens are stored
            // verbatim (trimmed); they are not numeric/range-validated.
            if index >= len {
                return Err(EditorProjectError::InvalidSettingsFieldValue {
                    field: field_part.to_string(),
                    message: format!("index {index} out of range (max {})", len - 1),
                });
            }
            let current = document
                .get(&base_field_key)
                .and_then(toml_edit::Item::as_str)
                .unwrap_or_default();
            let mut slots: Vec<String> = if current.is_empty() {
                Vec::new()
            } else {
                current
                    .split(',')
                    .map(|part| part.trim().to_string())
                    .collect()
            };
            slots.resize_with(len, String::new);
            slots.truncate(len);
            slots[index] = value.trim().to_string();
            document[&base_field_key] = toml_edit::value(slots.join(","));
        }
        _ => {
            let normalized = normalize_scalar_value(&field_def, value).map_err(|message| {
                EditorProjectError::InvalidSettingsFieldValue {
                    field: base_field_key.clone(),
                    message,
                }
            })?;
            document[&base_field_key] = normalized_value_to_item(&normalized);
        }
    }

    let after_bytes = document.to_string().into_bytes();
    let label = format!("Edit setting {category_key}/{field_part}");

    if after_bytes == before_bytes {
        // No-op: the file already holds this value (and was not freshly created,
        // since a created file starts empty and differs from any written bytes).
        return Ok(SettingsFileRewrite {
            label,
            file: settings_path,
            created: false,
            before_bytes: after_bytes.clone(),
            after_bytes,
        });
    }

    write_project_file_atomically(&settings_path, &after_bytes)?;
    state.record_settings_edit(label.clone());
    state.report_info(
        format!("Edited setting {category_key}/{field_part}."),
        "settings",
    );

    Ok(SettingsFileRewrite {
        label,
        file: settings_path,
        created,
        before_bytes,
        after_bytes,
    })
}

/// Convert a validated [`NormalizedValue`](crate::settings_fields::NormalizedValue)
/// into a `toml_edit` item for an in-place settings write. Float arrays (vec2/vec3)
/// become TOML float arrays.
fn normalized_value_to_item(value: &crate::settings_fields::NormalizedValue) -> toml_edit::Item {
    use crate::settings_fields::NormalizedValue;
    match value {
        NormalizedValue::Bool(flag) => toml_edit::value(*flag),
        NormalizedValue::Int(number) => toml_edit::value(*number),
        NormalizedValue::Float(number) => toml_edit::value(*number),
        NormalizedValue::Str(text) => toml_edit::value(text.clone()),
        NormalizedValue::FloatArray(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(*item);
            }
            toml_edit::value(array)
        }
    }
}

/// Edit one editable parameter of an asset, dispatching on the asset kind.
///
/// `field_key` is the inspector row's `field_key`, which equals the raw TOML key
/// (no section prefix), consistent with the "Material" and "Import" sections.
/// Material `.acaciadata` sources route to the material editor (editing the
/// source in place); sprite/texture and audio sources route to the import-
/// settings editor (editing the `.spriteimport` / `.audioimport` sidecar). The
/// edit is journaled into the returned [`AssetFilesystemOperation`] so undo/redo
/// restore the exact prior state, and the source asset is reimported so a running
/// viewport observes the change.
pub fn set_project_asset_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;

    // Dispatch on the source extension: sprite/texture and audio assets carry an
    // import-settings sidecar; everything else (materials) is edited in place.
    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if let Some((import_kind, descriptors)) = import_fields_for_extension(&extension) {
        return set_project_asset_import_field_journaled(
            state,
            &project_dir,
            &registry,
            id,
            asset_id,
            &source_file,
            import_kind,
            &descriptors,
            field_key,
            value,
        );
    }

    // A `.acaciadata` whose `type` header is a harvested data type (not a material
    // variant) is edited through the data path. Materials, non-`.acaciadata`
    // files, and data files with no known schema fall through to the material
    // path, which produces the appropriate not-editable error.
    if extension == "acaciadata" {
        if let Some(type_header) = read_data_type_header(&source_file) {
            if !is_material_type(&type_header) {
                let manifest = load_data_asset_manifest(&project_dir);
                if let Some(schema) = manifest.lookup(&type_header).cloned() {
                    return set_project_data_field_journaled(
                        state,
                        project_dir,
                        registry,
                        id,
                        asset_id,
                        source_file,
                        &schema,
                        field_key,
                        value,
                    );
                }
                // A data file whose type is not in the (possibly never-built)
                // manifest is not editable through the material path either; give
                // a data-specific error rather than the misleading "not a material".
                return Err(EditorProjectError::NotEditableDataAsset(
                    asset_id.to_string(),
                ));
            }
        }
    }

    set_project_material_field_journaled(
        state,
        project_dir,
        registry,
        id,
        asset_id,
        source_file,
        field_key,
        value,
    )
}

/// Read just the `type` header from a `.acaciadata` source file, or `None` if it
/// cannot be read/parsed or carries no header. Used by the asset-edit dispatch to
/// route a data file to the data path without parsing the whole document twice.
fn read_data_type_header(source_file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(source_file).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    table
        .get("type")
        .and_then(toml::Value::as_str)
        .map(ToString::to_string)
}

/// Material `.acaciadata` source edit: rewrite one TOML key in place via
/// `toml_edit`, preserving comments, ordering, the `type` header, and untouched
/// keys. The write is atomic and snapshotted for undo/redo; the asset is
/// reimported afterwards.
#[allow(clippy::too_many_arguments)]
fn set_project_material_field_journaled(
    state: &mut EditorState,
    project_dir: PathBuf,
    registry: AssetRegistry,
    id: AssetId,
    asset_id: &str,
    source_file: PathBuf,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?;

    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?;
    let material_type = document
        .get("type")
        .and_then(toml_edit::Item::as_str)
        .ok_or_else(|| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?
        .to_string();
    let descriptors = material_fields(&material_type)
        .ok_or_else(|| EditorProjectError::NotEditableMaterial(asset_id.to_string()))?;
    let descriptor = descriptors
        .iter()
        .find(|descriptor| descriptor.key == field_key)
        .ok_or_else(|| EditorProjectError::UnknownMaterialField {
            material_type: material_type.clone(),
            field: field_key.to_string(),
        })?;

    apply_material_field_edit(&mut document, descriptor, value)?;

    let after_text = document.to_string();
    let after_bytes = after_text.into_bytes();
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label: format!("Edit material {asset_id}.{field_key}"),
            project_dir,
            before_registry_toml: registry.to_toml()?,
            after_registry_toml: registry.to_toml()?,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    let registry_toml = registry.to_toml()?;
    state.replace_assets_undoable(
        format!("Edit material {asset_id}.{field_key}"),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited material {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        label: format!("Edit material {asset_id}.{field_key}"),
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Data `.acaciadata` source edit: rewrite one TOML key in place via `toml_edit`,
/// preserving comments, ordering, the `type` header, and untouched keys. The edit
/// is validated against the harvested `schema`, the write is atomic and
/// snapshotted for undo/redo, and the asset is reimported afterwards. Mirrors
/// [`set_project_material_field_journaled`] exactly; only the schema source (the
/// build-time [`DataTypeSchema`]) and the error variants differ.
#[allow(clippy::too_many_arguments)]
fn set_project_data_field_journaled(
    state: &mut EditorState,
    project_dir: PathBuf,
    registry: AssetRegistry,
    id: AssetId,
    asset_id: &str,
    source_file: PathBuf,
    schema: &DataTypeSchema,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;

    let descriptor = schema
        .fields
        .iter()
        .find(|descriptor| descriptor.key == field_key)
        .ok_or_else(|| EditorProjectError::UnknownDataField {
            data_type: schema.name.clone(),
            field: field_key.to_string(),
        })?;

    apply_data_field_edit(&mut document, descriptor, value)?;

    let after_text = document.to_string();
    let after_bytes = after_text.into_bytes();
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label: format!("Edit data {asset_id}.{field_key}"),
            project_dir,
            before_registry_toml: registry.to_toml()?,
            after_registry_toml: registry.to_toml()?,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    let registry_toml = registry.to_toml()?;
    state.replace_assets_undoable(
        format!("Edit data {asset_id}.{field_key}"),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited data {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        label: format!("Edit data {asset_id}.{field_key}"),
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Validate `value` against a harvested data `descriptor` and apply it onto
/// `document`. String and `AssetRef` fields clear the key when given an empty
/// value (so a field can be unset — an unset reference must not persist as an
/// empty string, mirroring [`apply_material_field_edit`]); every other
/// scalar/enum is parsed with the shared component value parser and written as
/// TOML. Array fields are read-only in the inspector and never reach this path;
/// if one is targeted anyway it is rejected.
fn apply_data_field_edit(
    document: &mut toml_edit::DocumentMut,
    descriptor: &DataFieldDescriptor,
    value: &str,
) -> Result<(), EditorProjectError> {
    use acacia_api_desc::FieldType;

    let key = descriptor.key.as_str();

    if matches!(descriptor.ty, FieldType::Array { .. }) {
        return Err(EditorProjectError::InvalidDataFieldValue {
            field: key.to_string(),
            message: "array fields are read-only in the data inspector".to_string(),
        });
    }

    // Asset references (and plain strings) clear the key when empty; a non-empty
    // value is stored trimmed.
    if matches!(
        descriptor.ty,
        FieldType::AssetRef { .. } | FieldType::String
    ) {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            document.as_table_mut().remove(key);
        } else {
            document[key] = toml_edit::value(trimmed.to_string());
        }
        return Ok(());
    }

    let parsed =
        parse_component_field_value(&descriptor.ty, value, "data", key).map_err(|err| {
            EditorProjectError::InvalidDataFieldValue {
                field: key.to_string(),
                message: err.to_string(),
            }
        })?;
    document[key] = toml_value_to_item(&parsed);
    Ok(())
}

/// Validate `value` against `descriptor` and apply it onto `document`. Texture
/// references and other string fields clear the key when given an empty value;
/// `alpha_mode` is validated against the loader's grammar; every other field is
/// parsed with the shared component value parser and written as TOML.
fn apply_material_field_edit(
    document: &mut toml_edit::DocumentMut,
    descriptor: &MaterialFieldDescriptor,
    value: &str,
) -> Result<(), EditorProjectError> {
    use acacia_api_desc::FieldType;

    let key = descriptor.key;

    // `alpha_mode` is a free-form string with a restricted grammar.
    if key == "alpha_mode" {
        let trimmed = value.trim();
        validate_alpha_mode(trimmed).map_err(|message| {
            EditorProjectError::InvalidMaterialFieldValue {
                field: key.to_string(),
                message,
            }
        })?;
        document[key] = toml_edit::value(trimmed.to_string());
        return Ok(());
    }

    // Texture references (and any other string field) clear the key when empty.
    if matches!(
        descriptor.ty,
        FieldType::AssetRef { .. } | FieldType::String
    ) {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            document.as_table_mut().remove(key);
        } else {
            document[key] = toml_edit::value(trimmed.to_string());
        }
        return Ok(());
    }

    let parsed =
        parse_component_field_value(&descriptor.ty, value, "material", key).map_err(|err| {
            EditorProjectError::InvalidMaterialFieldValue {
                field: key.to_string(),
                message: err.to_string(),
            }
        })?;
    document[key] = toml_value_to_item(&parsed);
    Ok(())
}

/// Mirror of `parse_alpha_mode` in `crates/acacia-material/src/loader.rs`: legal
/// values are `opaque`, `blend`, or `cutoff:<float>` (empty counts as opaque).
fn validate_alpha_mode(value: &str) -> Result<(), String> {
    if value.is_empty() || value == "opaque" || value == "blend" {
        return Ok(());
    }
    if let Some(threshold) = value.strip_prefix("cutoff:") {
        return threshold
            .parse::<f32>()
            .map(|_| ())
            .map_err(|err| format!("invalid cutoff threshold: {err}"));
    }
    Err(format!(
        "expected 'opaque', 'blend', or 'cutoff:<float>', got '{value}'"
    ))
}

/// Convert a parsed [`toml::Value`] into a `toml_edit` item for in-place writes.
/// Material fields only ever produce scalars and float arrays (vecs/colors).
fn toml_value_to_item(value: &toml::Value) -> toml_edit::Item {
    match value {
        toml::Value::String(text) => toml_edit::value(text.clone()),
        toml::Value::Integer(number) => toml_edit::value(*number),
        toml::Value::Float(number) => toml_edit::value(*number),
        toml::Value::Boolean(flag) => toml_edit::value(*flag),
        toml::Value::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                match item {
                    toml::Value::Float(number) => array.push(*number),
                    toml::Value::Integer(number) => array.push(*number),
                    toml::Value::Boolean(flag) => array.push(*flag),
                    toml::Value::String(text) => array.push(text.clone()),
                    _ => {}
                }
            }
            toml_edit::value(array)
        }
        other => toml_edit::value(other.to_string()),
    }
}

/// Edit one import-settings field of a sprite/texture or audio asset by writing
/// the explicit value into the `.spriteimport` / `.audioimport` sidecar next to
/// the source (creating the sidecar if absent). The rest of the sidecar
/// (comments, ordering, other keys, `[platform.*]` overrides) is preserved via
/// `toml_edit`. The edited sidecar is validated by deserializing it back through
/// the real `acacia-import` settings struct, then written atomically and
/// snapshotted for undo/redo (a freshly created sidecar is deleted on undo). The
/// source asset is reimported so a running viewport observes the change.
#[allow(clippy::too_many_arguments)]
fn set_project_asset_import_field_journaled(
    state: &mut EditorState,
    project_dir: &Path,
    registry: &AssetRegistry,
    id: AssetId,
    asset_id: &str,
    source_file: &Path,
    import_kind: ImportKind,
    descriptors: &[ImportFieldDescriptor],
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let descriptor = descriptors
        .iter()
        .find(|descriptor| descriptor.key == field_key)
        .ok_or_else(|| EditorProjectError::UnknownImportField {
            import_kind: import_kind.sidecar_extension().to_string(),
            field: field_key.to_string(),
        })?;

    let sidecar = source_file.with_file_name(format!(
        "{}.{}",
        source_file
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?,
        import_kind.sidecar_extension(),
    ));

    let existed = sidecar.exists();
    let before_bytes = if existed {
        std::fs::read(&sidecar)?
    } else {
        Vec::new()
    };
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidImportFieldValue {
            field: field_key.to_string(),
            message: format!("existing sidecar is not valid TOML: {err}"),
        }
    })?;

    apply_import_field_edit(&mut document, descriptor, value)?;

    // Validate the whole edited sidecar by round-tripping it through the real
    // `acacia-import` settings struct, so a bad combination is rejected before
    // it ever lands on disk.
    let after_text = document.to_string();
    validate_import_sidecar(import_kind, &after_text, field_key)?;
    let after_bytes = after_text.into_bytes();

    if existed && after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label: format!("Edit import {asset_id}.{field_key}"),
            project_dir: project_dir.to_path_buf(),
            before_registry_toml: registry.to_toml()?,
            after_registry_toml: registry.to_toml()?,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&sidecar, &after_bytes)?;
    let _ = import_project_file(project_dir, source_file, ProjectImportOptions::new(true));

    let registry_toml = registry.to_toml()?;
    state.replace_assets_undoable(
        format!("Edit import {asset_id}.{field_key}"),
        asset_entries_from_registry(project_dir, registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited import {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        label: format!("Edit import {asset_id}.{field_key}"),
        project_dir: project_dir.to_path_buf(),
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: sidecar,
            reimport_file: source_file.to_path_buf(),
            asset_id: id,
            created: !existed,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Validate `value` against `descriptor` and apply it onto the import-settings
/// `document`, writing into the descriptor's section table (creating the table
/// if absent). An empty value for a string/enum field clears the key, restoring
/// the inherited default.
fn apply_import_field_edit(
    document: &mut toml_edit::DocumentMut,
    descriptor: &ImportFieldDescriptor,
    value: &str,
) -> Result<(), EditorProjectError> {
    use acacia_api_desc::FieldType;

    let key = descriptor.key;
    let trimmed = value.trim();

    // An empty string/enum value clears the key (inherit the importer default).
    let clears_on_empty = matches!(descriptor.ty, FieldType::String | FieldType::Enum { .. });
    if clears_on_empty && trimmed.is_empty() {
        import_section_remove(document, descriptor.section, key);
        return Ok(());
    }

    let parsed =
        parse_component_field_value(&descriptor.ty, value, "import", key).map_err(|err| {
            EditorProjectError::InvalidImportFieldValue {
                field: key.to_string(),
                message: err.to_string(),
            }
        })?;
    let item = toml_value_to_item(&parsed);
    import_section_table_mut(document, descriptor.section)[key] = item;
    Ok(())
}

/// Mutable access to the section table the descriptor writes into, creating it
/// (as an implicit/dotted-free standard table) if it does not yet exist. For the
/// audio root section this is the document's root table.
fn import_section_table_mut<'a>(
    document: &'a mut toml_edit::DocumentMut,
    section: ImportSection,
) -> &'a mut toml_edit::Table {
    match section.table_key() {
        None => document.as_table_mut(),
        Some(table_key) => {
            if document.get(table_key).is_none() {
                document[table_key] = toml_edit::Item::Table(toml_edit::Table::new());
            }
            document[table_key]
                .as_table_mut()
                .expect("import section is a table")
        }
    }
}

/// Remove `key` from the descriptor's section table if present. Empty sections
/// left behind are harmless (they deserialize back to defaults).
fn import_section_remove(document: &mut toml_edit::DocumentMut, section: ImportSection, key: &str) {
    match section.table_key() {
        None => {
            document.as_table_mut().remove(key);
        }
        Some(table_key) => {
            if let Some(table) = document
                .get_mut(table_key)
                .and_then(|item| item.as_table_mut())
            {
                table.remove(key);
            }
        }
    }
}

/// Reject a sidecar edit whose result no longer deserializes into the real
/// `acacia-import` settings struct (the source of truth for the schema).
fn validate_import_sidecar(
    import_kind: ImportKind,
    text: &str,
    field_key: &str,
) -> Result<(), EditorProjectError> {
    let result: Result<(), String> = match import_kind {
        ImportKind::Sprite => toml::from_str::<SpriteImportSettings>(text)
            .map(|_| ())
            .map_err(|err| err.to_string()),
        ImportKind::Audio => toml::from_str::<AudioImportSettings>(text)
            .map(|_| ())
            .map_err(|err| err.to_string()),
    };
    result.map_err(|message| EditorProjectError::InvalidImportFieldValue {
        field: field_key.to_string(),
        message,
    })
}

pub fn delete_project_asset(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let removed_entry = remove_asset_entries_for_delete(&mut entries, id, asset_id)?;

    if removed_entry.path == source_path_from_registry_path(&removed_entry.path) {
        if let Ok((_, asset_file)) =
            existing_project_relative_file(&project_dir, &removed_entry.path)
        {
            if asset_file.is_file() {
                std::fs::remove_file(asset_file)?;
            }
        }
    }

    let registry = registry_from_entries(entries)?;
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Removed asset {asset_id}"), "assets");
    Ok(())
}

pub fn delete_project_asset_journaled(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let before_registry_toml = registry.to_toml()?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let removed_entry = remove_asset_entries_for_delete(&mut entries, id, asset_id)?;

    let mut moves = Vec::new();
    if removed_entry.path == source_path_from_registry_path(&removed_entry.path) {
        if let Ok((_, asset_file)) =
            existing_project_relative_file(&project_dir, &removed_entry.path)
        {
            if asset_file.is_file() {
                let trash_file = editor_asset_trash_file(&project_dir, &removed_entry);
                moves.push(AssetFileMove {
                    from: asset_file,
                    to: trash_file,
                });
            }
        }
    }
    apply_asset_file_moves(moves.clone())?;

    let after_registry = registry_from_entries(entries)?;
    let after_registry_toml = after_registry.to_toml()?;
    write_asset_registry(&registry_path, &after_registry)?;
    state.replace_assets_undoable(
        format!("Delete asset {asset_id}"),
        asset_entries_from_registry(&project_dir, &after_registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Removed asset {asset_id}"), "assets");

    Ok(AssetFilesystemOperation {
        label: format!("Delete asset {asset_id}"),
        project_dir,
        before_registry_toml,
        after_registry_toml,
        moves,
        rewrites: Vec::new(),
    })
}

pub fn create_project_script_asset(
    state: &mut EditorState,
    script_name: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let manifest = ProjectManifest::load(&project_dir)?;
    let class_name = normalize_script_class_name(script_name)?;
    scaffold::ensure_csproj(&project_dir, &manifest.project.name)?;
    write_directory_build_props_if_available(&project_dir)?;
    let namespace = project_script_namespace(&manifest.project.name);
    let script_path = project_dir
        .join("assets/scripts")
        .join(format!("{class_name}.cs"));
    if script_path.exists() {
        return Err(EditorProjectError::ScriptExists(
            script_path.display().to_string(),
        ));
    }

    std::fs::write(&script_path, script_template(&namespace, &class_name))?;
    if let Err(err) = register_project_asset(state, &format!("assets/scripts/{class_name}.cs")) {
        let _ = std::fs::remove_file(&script_path);
        return Err(err);
    }
    state.report_info(format!("Created C# script {class_name}."), "scripting");
    state.mark_scripts_dirty();
    Ok(())
}

/// Generate a primitive mesh (cube/sphere/plane/capsule), write it to
/// `assets/meshes/<name>.mesh` in the ACM runtime format, and import it so it
/// becomes a fully loadable `Mesh` asset (cache + registry). Returns the new
/// asset's project-relative path and id. This lets the editor create geometry
/// without an external modeling tool.
/// Create an empty animation-clip asset at `assets/animations/<name>.acclip`
/// (the animation window's "New Clip") and reconcile it into the registry.
/// Returns the project-relative path. The clip starts with no skeleton and no
/// tracks -- a blank timeline the editor then populates.
pub fn create_animation_clip_asset(
    state: &mut EditorState,
    name: &str,
    duration: f32,
    sample_rate: f32,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/animations/{stem}.acclip");
    let clip_path = project_dir.join(&relative_path);
    if clip_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            clip_path.display().to_string(),
        ));
    }
    if let Some(parent) = clip_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let clip = acacia_animation::AnimationClip3D::new(
        acacia_core::AssetId::NIL,
        duration.max(0.0),
        sample_rate.max(1.0),
    );
    let bytes = bincode::serialize(&clip)
        .map_err(|err| EditorProjectError::AssetEncodeFailed(err.to_string()))?;
    std::fs::write(&clip_path, bytes)?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(format!("Created animation clip {stem}."), "assets");
    Ok(relative_path)
}

/// Default markup for a freshly created UI document (the UI builder's "New
/// Document"). Valid UXML/HTML that `acacia_ui::parse_ui_document` parses into a
/// panel with a label and a button.
const DEFAULT_UI_DOCUMENT: &str = "<ui>\n  <panel class=\"root\">\n    <label text=\"New Document\"></label>\n    <button text=\"Click\"></button>\n  </panel>\n</ui>\n";

/// Create a UI document asset at `assets/ui/<name>.uxml` from a default template
/// and reconcile it into the registry (the UI builder's "New Document"). Returns
/// the project-relative path. The runtime loads UI markup via the UIDocument
/// loader; the editor only needs the file plus a registry record.
pub fn create_ui_document_asset(
    state: &mut EditorState,
    name: &str,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/ui/{stem}.uxml");
    let document_path = project_dir.join(&relative_path);
    if document_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            document_path.display().to_string(),
        ));
    }
    if let Some(parent) = document_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&document_path, DEFAULT_UI_DOCUMENT)?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(format!("Created UI document {stem}."), "assets");
    Ok(relative_path)
}

/// Write a node asset [`NodeFile`] to `assets/node-assets/<name>.acacia` and
/// reconcile it into the asset registry so the browser and `NodeAssets` can see
/// it. Returns the project-relative path. The asset is loaded by path when
/// instantiated, so it needs only the file and a registry record, not an
/// import-cache entry.
pub fn write_node_asset(
    state: &mut EditorState,
    name: &str,
    node_asset: &NodeFile,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/node-assets/{stem}.acacia");
    let node_asset_path = project_dir.join(&relative_path);
    if node_asset_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            node_asset_path.display().to_string(),
        ));
    }
    if let Some(parent) = node_asset_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_node_file(&node_asset_path, node_asset)?;
    // reconcile_source_assets (inside load_asset_registry) picks up the new
    // .acacia file and records it in the registry.
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(format!("Created node asset {stem}."), "assets");
    Ok(relative_path)
}

pub fn create_primitive_mesh_asset(
    state: &mut EditorState,
    shape: &str,
    name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let mesh = match shape {
        "cube" => acacia_mesh::cube_mesh(),
        "sphere" => acacia_mesh::sphere_mesh(32, 16),
        "plane" => acacia_mesh::plane_mesh(),
        "capsule" => acacia_mesh::capsule_mesh(32, 8),
        other => return Err(EditorProjectError::UnsupportedPrimitive(other.to_string())),
    };
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/meshes/{stem}.mesh");
    let mesh_path = project_dir.join(&relative_path);
    if mesh_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            mesh_path.display().to_string(),
        ));
    }
    if let Some(parent) = mesh_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&mesh_path, acacia_mesh::encode_mesh(&mesh))?;
    let asset_id = match import_project_asset(state, &relative_path, false) {
        Ok(id) => id,
        Err(err) => {
            let _ = std::fs::remove_file(&mesh_path);
            return Err(err);
        }
    };
    state.report_info(format!("Created {shape} mesh {stem}."), "assets");
    Ok((relative_path, asset_id))
}

/// Create an unlit material asset at `assets/materials/<name>.acaciadata` with
/// the given base color and import it so it loads at runtime. Returns the new
/// asset's project-relative path and id.
pub fn create_material_asset(
    state: &mut EditorState,
    name: &str,
    base_color: [f32; 4],
) -> Result<(String, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/materials/{stem}.acaciadata");
    let material_path = project_dir.join(&relative_path);
    if material_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            material_path.display().to_string(),
        ));
    }
    if let Some(parent) = material_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let [r, g, b, a] = base_color;
    let content = format!(
        "type = \"acacia.material.unlit\"\n\nbase_color = [{r}, {g}, {b}, {a}]\nalpha_mode = \"opaque\"\n"
    );
    std::fs::write(&material_path, content)?;
    let asset_id = match import_project_asset(state, &relative_path, false) {
        Ok(id) => id,
        Err(err) => {
            let _ = std::fs::remove_file(&material_path);
            return Err(err);
        }
    };
    state.report_info(format!("Created material {stem}."), "assets");
    Ok((relative_path, asset_id))
}

/// Create a data asset at `assets/data/<stem>.acaciadata` for the harvested data
/// type named by `type_name` (its short or fully qualified name) and import it so
/// it loads at runtime. The file is a flat TOML document: a `type` header set to
/// the schema's short name (mirroring how a `.acaciadata` data file is keyed at
/// runtime) followed by one line per schema field seeded with a zero/default value
/// that round-trips through the inspector's parse/format machinery.
///
/// Modeled on [`create_material_asset`]: validate, write, import, and roll the file
/// back if the import fails. Unlike materials — whose types are a fixed table — the
/// type must exist in the build-time [`DataAssetManifest`]; a never-built or unknown
/// type is rejected with [`EditorProjectError::UnknownDataType`] so the caller can
/// point the user at Build Scripts.
pub fn create_data_asset(
    state: &mut EditorState,
    type_name: &str,
    name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let manifest = load_data_asset_manifest(&project_dir);
    let schema = manifest
        .lookup(type_name)
        .ok_or_else(|| EditorProjectError::UnknownDataType(type_name.to_string()))?
        .clone();
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/data/{stem}.acaciadata");
    let data_path = project_dir.join(&relative_path);
    if data_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            data_path.display().to_string(),
        ));
    }
    if let Some(parent) = data_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&data_path, default_data_asset_document(&schema))?;
    let asset_id = match import_project_asset(state, &relative_path, false) {
        Ok(id) => id,
        Err(err) => {
            let _ = std::fs::remove_file(&data_path);
            return Err(err);
        }
    };
    state.report_info(
        format!("Created {} data asset {stem}.", schema.name),
        "assets",
    );
    Ok((relative_path, asset_id))
}

/// Build the initial TOML body for a freshly created data asset: the `type` header
/// (the schema's short name) followed by one `key = <default>` line per harvested
/// field. The default is the type's zero value, formatted so the inspector's
/// `parse_component_field_value` accepts it verbatim on the next edit.
fn default_data_asset_document(schema: &DataTypeSchema) -> String {
    let mut document = format!("type = \"{}\"\n", schema.name);
    if !schema.fields.is_empty() {
        document.push('\n');
        for field in &schema.fields {
            document.push_str(&field.key);
            document.push_str(" = ");
            document.push_str(&default_field_toml(&field.ty));
            document.push('\n');
        }
    }
    document
}

/// The zero/default value for a harvested field type, rendered as a TOML literal.
/// Scalars get their natural zero, strings/refs an empty string, fixed-width vector
/// types a zero array of the right arity (color defaults to opaque black), enums the
/// first declared variant (empty string when the variant set is empty), and arrays
/// an empty list. Types the harvested schema never emits (table/bytes/custom) fall
/// back to an empty string so the document is always valid TOML.
fn default_field_toml(ty: &acacia_api_desc::FieldType) -> String {
    use acacia_api_desc::FieldType;

    match ty {
        FieldType::Bool => "false".to_string(),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => "0".to_string(),
        FieldType::F32 | FieldType::F64 => "0.0".to_string(),
        FieldType::String | FieldType::AssetRef { .. } | FieldType::EntityRef => "\"\"".to_string(),
        FieldType::Vec2 => "[0.0, 0.0]".to_string(),
        FieldType::Vec3 => "[0.0, 0.0, 0.0]".to_string(),
        FieldType::Vec4 | FieldType::Quat => "[0.0, 0.0, 0.0, 0.0]".to_string(),
        FieldType::Color => "[0.0, 0.0, 0.0, 1.0]".to_string(),
        FieldType::Enum { variants } => match variants.first() {
            Some(variant) => format!("\"{variant}\""),
            None => "\"\"".to_string(),
        },
        FieldType::Array { .. } => "[]".to_string(),
        FieldType::Table { .. } | FieldType::Bytes | FieldType::Custom { .. } => "\"\"".to_string(),
    }
}

/// Validate an asset file stem (single path segment, no extension/separators).
fn normalize_asset_stem(name: &str) -> Result<String, EditorProjectError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('.')
        || trimmed == "."
        || trimmed == ".."
    {
        return Err(EditorProjectError::InvalidAssetName(name.to_string()));
    }
    Ok(trimmed.to_string())
}

/// Build a runnable player (game) for the open project by invoking the existing
/// `acacia build` pipeline as a subprocess — the same way [`build_project_scripts`]
/// shells out to `dotnet`. The editor binary *is* the `acacia` CLI, so it
/// self-invokes via `current_exe`. Returns the last line of the build's log
/// (which carries `build output: <dir>`), or the captured failure output.
pub fn build_project_player(
    state: &EditorState,
    options: &PlayerBuildOptions,
) -> Result<String, EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    let exe = std::env::current_exe()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let args = player_build_args(state.project_path(), options);
    let output = Command::new(&exe)
        .args(&args)
        .output()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let summary = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("player build complete")
            .to_string();
        Ok(summary)
    } else {
        Err(EditorProjectError::PlayerBuildFailed(
            stderr.trim().to_string(),
        ))
    }
}

/// Everything the blocking script build needs, gathered on the UI thread so the
/// off-thread [`run_build_scripts_blocking`] never touches `EditorState`. The only
/// state input to a script build is the open project's directory, so this is just
/// that path — but keeping it in a struct lets the worker carry it across the
/// thread boundary by value and leaves room to grow without re-threading callers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildScriptsParams {
    /// Absolute path to the open project's root directory.
    pub project_dir: PathBuf,
}

/// What a successful blocking build produced, to be applied back into
/// [`EditorState`] on the UI thread by [`EditorService::apply_script_build_result`].
/// Carries the data the old in-line body wrote to state — the console message,
/// the discovered script behaviors, and the output directory (for callers that
/// want it as a value) — so applying it is pure state mutation with no I/O.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildOutcome {
    /// Directory the compiled scripts and behavior manifest were written to.
    pub output_dir: PathBuf,
    /// The compiled script behaviors discovered from the freshly built manifest.
    pub behaviors: Vec<ScriptBehaviorEntry>,
    /// The informational console line the build reports on success.
    pub info_message: String,
}

/// Gather the [`BuildScriptsParams`] for the open project. Pure with respect to
/// the project path: it only validates that a project is open (a non-empty path),
/// so it can run on the UI thread before handing the params to a build thread.
/// Anything the blocking run derives from the project dir (manifest, csproj,
/// output dir) is resolved inside [`run_build_scripts_blocking`], off-thread.
pub fn prepare_build_scripts_params(
    project_path: &str,
) -> Result<BuildScriptsParams, EditorProjectError> {
    if project_path.is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    Ok(BuildScriptsParams {
        project_dir: PathBuf::from(project_path),
    })
}

/// Cooperative + forceful cancellation handle for a running script build,
/// shared between the build worker thread (which polls it) and the UI side
/// (which trips it when the user clicks Cancel in the Tasks panel).
///
/// # Kill design
///
/// The build runs several external processes in sequence (`dotnet build`, then
/// the field-scanner's `dotnet run`). Cancellation has two prongs that together
/// stop the build promptly without leaking a runaway child:
///
/// 1. **`requested`** — an `AtomicBool` the worker checks *between* stages (and
///    before launching the next process), so a cancel that lands while no child
///    is live still aborts before more work starts.
/// 2. **`child`** — the currently-live [`Child`] is parked in a shared slot for
///    the duration of each external command. [`Self::cancel`] sets `requested`
///    and calls `child.kill()` on whatever is parked, so a cancel that lands
///    mid-`dotnet build` terminates that process immediately rather than waiting
///    for it to finish.
///
/// `Child::wait_with_output()` *consumes* the child, which would make it
/// impossible to also keep it reachable from the canceller. So the worker does
/// not use `wait_with_output`: [`run_cancellable_command`] parks the `Child` in
/// the slot, drains its piped stdout/stderr on helper threads (avoiding a
/// pipe-buffer deadlock), and polls `try_wait()` — leaving the `Child` in the
/// slot, killable by another thread, until it exits. std alone gives us
/// everything needed; no extra dependency.
///
/// A killed `dotnet build` may leave partial output in the script output dir.
/// We deliberately do not stage output through a temp dir: MSBuild is tolerant
/// of interrupted builds (the next build re-resolves and overwrites), and the
/// cancelled result is never applied to editor state, so a partial tree is
/// inert until the user runs another build.
#[derive(Clone, Debug, Default)]
pub struct BuildCancelHandle {
    requested: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl BuildCancelHandle {
    /// Fresh handle for a build that has not been cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether cancellation has been requested. The worker checks this between
    /// stages to abort before launching the next external process.
    pub fn is_cancelled(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }

    /// Trip the handle: mark cancellation requested and kill the live child (if
    /// any). Safe to call from a thread other than the worker, and idempotent.
    pub fn cancel(&self) {
        self.requested.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(child) = guard.as_mut() {
                // Best effort: the child may have already exited, in which case
                // kill() errors harmlessly.
                let _ = child.kill();
            }
        }
    }

    /// Park `child` in the shared slot so [`Self::cancel`] can reach it, taking
    /// out (and dropping, killing) any stale child first. Returns an error only
    /// if the mutex is poisoned, which we surface as a build failure.
    fn park(&self, child: Child) -> Result<(), EditorProjectError> {
        let mut guard = self
            .child
            .lock()
            .map_err(|_| EditorProjectError::DotnetUnavailable("cancel handle poisoned".into()))?;
        *guard = Some(child);
        Ok(())
    }

    /// Remove the parked child from the slot (after it has exited), so a later
    /// cancel does not try to kill a reaped process.
    fn unpark(&self) -> Option<Child> {
        self.child.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Spawn `command` with piped stdout/stderr, park its child in `cancel` so the
/// UI thread can kill it, drain the pipes on helper threads, and poll until it
/// exits. Returns the captured [`Output`], or [`EditorProjectError::BuildCancelled`]
/// if the handle was tripped (the child is killed and reaped before returning).
///
/// This is the cancellable replacement for `Command::output()`; it keeps the
/// same capture semantics (full stdout/stderr collected) while leaving the
/// `Child` reachable from another thread for the kill path.
fn run_cancellable_command(
    mut command: Command,
    cancel: &BuildCancelHandle,
    spawn_err: impl Fn(std::io::Error) -> EditorProjectError,
) -> Result<Output, EditorProjectError> {
    // A cancel that already landed before we spawn anything: abort now so we do
    // not launch a process we are about to kill.
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(&spawn_err)?;

    // Take the pipe ends before parking the child so the reader threads own them
    // independently of the slot; draining concurrently prevents a full pipe
    // buffer from blocking the child (and thus our try_wait loop).
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    cancel.park(child)?;

    let stdout_reader = std::thread::spawn(move || drain_pipe(stdout_pipe));
    let stderr_reader = std::thread::spawn(move || drain_pipe(stderr_pipe));

    // Poll for exit, leaving the child in the slot so cancel() can kill it.
    let status = loop {
        let exited = {
            let mut guard = cancel.child.lock().map_err(|_| {
                EditorProjectError::DotnetUnavailable("cancel handle poisoned".into())
            })?;
            match guard.as_mut() {
                Some(child) => child.try_wait().map_err(&spawn_err)?,
                // cancel() killed and could not have removed it, but guard against
                // a missing child defensively.
                None => None,
            }
        };
        if let Some(status) = exited {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };

    // Reap the child out of the slot and collect the drained output. The reader
    // threads finish once their pipe closes (on child exit or kill).
    let _ = cancel.unpark();
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();

    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }

    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Read a child pipe to EOF into a byte buffer, returning whatever was read
/// (empty on any error or a `None` pipe). Runs on a helper thread so the parent
/// never blocks on a full pipe buffer.
fn drain_pipe<R: std::io::Read>(pipe: Option<R>) -> Vec<u8> {
    let mut buffer = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut buffer);
    }
    buffer
}

/// Run the blocking C# script build: scaffold/refresh build inputs, shell out to
/// `dotnet build`, run the field scanner, and load the resulting behavior
/// manifest. Takes no `EditorState`, so it is safe to call on a background
/// thread; the success data is returned as a [`BuildOutcome`] for the UI thread
/// to apply via [`EditorService::apply_script_build_result`].
///
/// `cancel` lets the UI abort the build: it is checked between stages and used
/// to kill the live `dotnet` process (see [`BuildCancelHandle`]). A cancelled
/// build returns [`EditorProjectError::BuildCancelled`], distinct from a real
/// failure, so callers can flip the job to `Cancelled` instead of `Failed`.
pub fn run_build_scripts_blocking(
    params: &BuildScriptsParams,
    cancel: &BuildCancelHandle,
) -> Result<BuildOutcome, EditorProjectError> {
    let project_dir = &params.project_dir;
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let manifest = ProjectManifest::load(project_dir)?;
    refresh_directory_build_props(project_dir)?;
    let csproj = scaffold::ensure_csproj(project_dir, &manifest.project.name)?;
    let output_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&output_dir)?;

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Debug")
        .arg("-o")
        .arg(&output_dir)
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .current_dir(project_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(EditorProjectError::DotnetBuildFailed(format!(
            "stdout: {}; stderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner(
        &csproj,
        &output_dir,
        &project_dir.join(".acacia-cache/field-scanner/editor"),
        cancel,
    )?;

    let behaviors = load_script_behavior_manifest(project_dir)?;
    Ok(BuildOutcome {
        info_message: format!("C# scripts built to {}.", output_dir.display()),
        output_dir,
        behaviors,
    })
}

/// Synchronous script build: prepare params from `state`, run the blocking build,
/// and apply the result back into `state`. Reimplemented on top of the split
/// prepare/run/apply trio so the synchronous host route and the background job
/// share one code path with identical behavior. The state writes here mirror
/// [`EditorService::apply_script_build_result`].
pub fn build_project_scripts(state: &mut EditorState) -> Result<(), EditorProjectError> {
    let params = prepare_build_scripts_params(state.project_path())?;
    // The synchronous host route is not user-cancellable; hand it a fresh,
    // never-tripped handle so it behaves exactly as before.
    let outcome = run_build_scripts_blocking(&params, &BuildCancelHandle::new())?;
    state.report_info(outcome.info_message, "scripting");
    state.set_script_behavior_manifest(outcome.behaviors, None);
    state.mark_scripts_saved();
    Ok(())
}

pub fn import_project_asset(
    state: &mut EditorState,
    path: &str,
    force: bool,
) -> Result<AssetId, EditorProjectError> {
    import_project_asset_with_options(state, path, ProjectImportOptions::new(force))
        .map(|outcome| outcome.asset_id)
}

pub fn import_project_asset_with_options(
    state: &mut EditorState,
    path: &str,
    options: ProjectImportOptions,
) -> Result<ProjectImportOutcome, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let source_file = resolve_asset_source_file(&project_dir, &relative_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(relative_path.clone()))?;

    let outcome = import_project_file(&project_dir, &source_file, options)?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(
        format!(
            "Imported asset {relative_path} with importer {}.",
            outcome.importer_id
        ),
        "assets",
    );
    Ok(outcome)
}

pub fn reimport_project_asset(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetId, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?;

    let outcome = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true))?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(
        format!(
            "Reimported asset {source_path} with importer {}.",
            outcome.importer_id
        ),
        "assets",
    );
    Ok(outcome.asset_id)
}

pub fn reimport_stale_project_assets(
    state: &mut EditorState,
) -> Result<Vec<AssetId>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let mut stale_source_paths =
        load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Full)?
            .into_iter()
            .filter(|asset| asset.lifecycle_state == AssetLifecycleState::ImportStale)
            .map(|asset| source_path_from_registry_path(&asset.path))
            .collect::<Vec<_>>();
    stale_source_paths.sort();
    stale_source_paths.dedup();

    let mut imported = Vec::new();
    for source_path in stale_source_paths {
        imported.push(import_project_asset(state, &source_path, true)?);
    }
    if imported.is_empty() {
        state.report_info("No stale assets to reimport.", "assets");
    } else {
        state.report_info(
            format!("Reimported {} stale assets.", imported.len()),
            "assets",
        );
    }
    Ok(imported)
}

pub fn create_project_into_state(
    state: &mut EditorState,
    path: impl AsRef<Path>,
    template: ProjectTemplate,
) -> Result<LoadedProjectInfo, EditorProjectError> {
    let project_dir = project_dir_from_create_path(path.as_ref())?;
    let name = project_dir
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("acacia-project");

    let engine_paths = resolve_engine_paths();
    scaffold::create_project(
        &project_dir,
        name,
        scaffold::ScaffoldOptions {
            template,
            engine_paths: engine_paths.as_ref(),
            ..Default::default()
        },
    )?;
    open_project_into_state(state, project_dir)
}

fn normalize_project_dir(path: &Path) -> Result<PathBuf, EditorProjectError> {
    if path.as_os_str().is_empty() {
        return Err(EditorProjectError::EmptyPath);
    }

    let project_dir = if path.file_name().and_then(|value| value.to_str()) == Some("acacia.toml") {
        path.parent()
            .ok_or_else(|| EditorProjectError::InvalidPath(path.display().to_string()))?
            .to_path_buf()
    } else {
        path.to_path_buf()
    };

    if project_dir.as_os_str().is_empty() {
        return Err(EditorProjectError::InvalidPath(path.display().to_string()));
    }

    Ok(project_dir)
}

fn project_dir_from_create_path(path: &Path) -> Result<PathBuf, EditorProjectError> {
    if path.as_os_str().is_empty() {
        return Err(EditorProjectError::EmptyPath);
    }

    if path.file_name().and_then(|value| value.to_str()) == Some("acacia.toml") {
        return Err(EditorProjectError::InvalidPath(path.display().to_string()));
    }

    Ok(path.to_path_buf())
}

struct LoadedScene {
    relative_path: String,
    node_file: NodeFile,
}

fn load_startup_scene(
    project_dir: &Path,
    manifest: &ProjectManifest,
) -> Result<Option<LoadedScene>, EditorProjectError> {
    let Some(scene_path) = &manifest.build.startup_scene else {
        return Ok(None);
    };

    let (scene_path, scene_file) = existing_project_relative_file(project_dir, scene_path)?;
    let content = read_node_file(&scene_file)?;
    let node_file: NodeFile = toml::from_str(&content).map_err(acacia_node::NodeError::from)?;
    Ok(Some(LoadedScene {
        relative_path: scene_path,
        node_file,
    }))
}

/// Load an arbitrary project-relative scene file (`Scene.Open` / switch active
/// scene). Returns the normalized path plus the parsed `NodeFile`.
pub fn load_project_scene_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, NodeFile), EditorProjectError> {
    let (scene_path, scene_file) = existing_project_relative_file(project_dir, relative_path)?;
    let content = read_node_file(&scene_file)?;
    let node_file: NodeFile = toml::from_str(&content).map_err(acacia_node::NodeError::from)?;
    Ok((scene_path, node_file))
}

fn scene_nodes_from_file(node_file: NodeFile) -> Vec<SceneNode> {
    node_file
        .nodes
        .into_iter()
        .map(SceneNode::from_node_data)
        .collect()
}

fn load_asset_registry(project_dir: &Path) -> Result<Vec<AssetEntry>, EditorProjectError> {
    load_asset_registry_with_scan(project_dir, AssetLifecycleScan::Fast)
}

fn load_asset_registry_with_scan(
    project_dir: &Path,
    scan: AssetLifecycleScan,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    if reconcile_source_assets(project_dir, &mut registry)? {
        write_asset_registry(&registry_path, &registry)?;
    }
    asset_entries_from_registry(project_dir, &registry, scan)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AssetLifecycleScan {
    Fast,
    Full,
}

/// Source asset extensions registered directly into the registry (no import
/// pipeline). Binary/imported assets (textures, meshes, fbx) are intentionally
/// excluded — they are registered by [`import_project_file`].
const SOURCE_ASSET_EXTENSIONS: &[&str] = &[
    "cs",
    "acaciadata",
    "acacia",
    "acacia-material",
    "uxml",
    "html",
    "acclip",
];

/// Reconcile the registry with the project's `assets/` tree: register any
/// source asset files that exist on disk but are absent from the registry.
/// This mirrors Unity's `AssetDatabase.Refresh` so files created outside the
/// editor (or by an older scaffold) become visible/attachable. Returns whether
/// the registry was modified.
fn reconcile_source_assets(
    project_dir: &Path,
    registry: &mut AssetRegistry,
) -> Result<bool, EditorProjectError> {
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Ok(false);
    }
    let mut discovered = Vec::new();
    collect_source_asset_files(&assets_dir, &mut discovered)?;
    let mut changed = false;
    for absolute in discovered {
        let Ok(relative) = absolute.strip_prefix(project_dir) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let Ok(relative) = normalize_asset_path(&relative) else {
            continue;
        };
        if registry.lookup_by_path(&relative).is_none() {
            registry.register(&relative);
            changed = true;
        }
    }
    Ok(changed)
}

fn collect_source_asset_files(
    dir: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), EditorProjectError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_source_asset_files(&path, out)?;
        } else if file_type.is_file() {
            // Skip generated C# (`*.g.cs`) — not authoring assets.
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".g.cs"))
            {
                continue;
            }
            let is_source = path
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|ext| SOURCE_ASSET_EXTENSIONS.contains(&ext));
            if is_source {
                out.push(path);
            }
        }
    }
    Ok(())
}

fn import_project_file(
    project_dir: &Path,
    source_file: &Path,
    options: ProjectImportOptions,
) -> Result<ProjectImportOutcome, EditorProjectError> {
    let cache_dir = project_dir.join(".acacia-cache/imports");
    let registry_path = project_dir.join("assets.registry");
    let manifest_path = cache_dir.join("import.manifest");
    let mut pipeline = ImporterRegistry::with_defaults().into_pipeline(project_dir, &cache_dir);
    pipeline.load_state_from_paths(&registry_path, &manifest_path)?;
    let outcome = pipeline.import_file_with_options(
        source_file,
        ImportOptions {
            force: options.force,
            importer_id: options.importer_id,
        },
    )?;
    pipeline.save_state_to_paths(&registry_path, &manifest_path)?;
    Ok(project_import_outcome(outcome))
}

fn project_import_outcome(outcome: ImportOutcome) -> ProjectImportOutcome {
    ProjectImportOutcome {
        asset_id: outcome.asset_id,
        importer_id: outcome.importer_id,
        source_path: outcome.source_path,
        skipped: outcome.skipped,
    }
}

fn read_asset_registry(registry_path: &Path) -> Result<AssetRegistry, EditorProjectError> {
    if !registry_path.exists() {
        return Ok(AssetRegistry::new());
    }

    Ok(AssetRegistry::from_toml(&std::fs::read_to_string(
        registry_path,
    )?)?)
}

fn write_asset_registry(
    registry_path: &Path,
    registry: &AssetRegistry,
) -> Result<(), EditorProjectError> {
    write_project_file_atomically(registry_path, registry.to_toml()?.as_bytes())?;
    Ok(())
}

fn asset_entries_from_registry(
    project_dir: &Path,
    registry: &AssetRegistry,
    scan: AssetLifecycleScan,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let import_manifest = read_import_manifest(project_dir)?;
    // The harvested data-asset schema is read once per registry rebuild (mirroring
    // the import manifest) and reused for every entry. A missing/invalid manifest
    // degrades to an empty schema, so data assets still render — just with the
    // "run Build Scripts" hint instead of editable rows.
    let data_manifest = load_data_asset_manifest(project_dir);
    registry
        .all_entries()
        .iter()
        .map(|entry| {
            asset_entry_from_registry_entry(
                project_dir,
                entry,
                &import_manifest,
                &data_manifest,
                scan,
            )
        })
        .collect()
}

/// Load the harvested data-asset schema from the editor's scripts-native output.
/// A missing or invalid manifest is not fatal here: the data inspector falls back
/// to a read-only hint, so a never-built project still lists its data assets.
fn load_data_asset_manifest(project_dir: &Path) -> DataAssetManifest {
    let scripts_native = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    DataAssetManifest::load(&scripts_native).unwrap_or_default()
}

/// Refresh the cached data-asset type names from the project's harvested manifest
/// into `state`, so the snapshot's "New Data Asset" type list reflects the current
/// schema. Called wherever the asset registry is reloaded (project open, asset
/// refresh after a script build). A never-built project yields an empty list.
fn refresh_data_asset_type_names(state: &mut EditorState, project_dir: &Path) {
    state.set_data_asset_type_names(load_data_asset_manifest(project_dir).type_names());
}

fn asset_entry_from_registry_entry(
    project_dir: &Path,
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    data_manifest: &DataAssetManifest,
    scan: AssetLifecycleScan,
) -> Result<AssetEntry, EditorProjectError> {
    let path = entry.path.clone();
    let kind = entry
        .type_name
        .clone()
        .unwrap_or_else(|| infer_asset_kind(&path).to_string());
    let key = entry
        .key
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default();
    let lifecycle_state = asset_lifecycle_state(project_dir, entry, import_manifest, scan)?;
    let import_fingerprint = import_manifest
        .get_for_profile(entry.id, &PlatformProfile::default().name)
        .map(|manifest_entry| manifest_entry.input_fingerprint.clone())
        .unwrap_or_default();
    // A data asset's concrete type (its `.acaciadata` `type` header) is the
    // ScriptableObject-style identity; surface it in the read-only Kind row so the
    // meta reads "WeaponStatsData (Data)" rather than the bare registry "Data".
    // Material `.acaciadata` files return `None` here (their type is the shader,
    // shown by the material section), so this never relabels a material.
    let data_type_name = data_type_name_for_entry(project_dir, &path);
    let kind_label = data_kind_label(&kind, data_type_name.as_deref());
    let mut inspector_fields = vec![
        InspectorField::new("Asset", "Id", entry.id.to_string()),
        InspectorField::new("Asset", "Kind", kind_label),
        InspectorField::new("Asset", "Path", path.clone()),
        InspectorField::new("Asset", "Key", key),
        InspectorField::new("Asset", "Labels", entry.labels.join(", ")),
        InspectorField::new("Import", "State", lifecycle_state.label()),
    ];
    inspector_fields.extend(material_inspector_fields(project_dir, &entry.path));
    inspector_fields.extend(data_inspector_fields(
        project_dir,
        &entry.path,
        data_manifest,
    ));
    inspector_fields.extend(import_inspector_fields(project_dir, &entry.path));

    let mut asset_entry =
        AssetEntry::new(entry.id.to_string(), asset_name(&path), kind, path.clone())
            .with_labels(entry.labels.clone())
            .with_lifecycle_state(lifecycle_state.clone())
            .with_import_fingerprint(import_fingerprint)
            .with_inspector_fields(inspector_fields);
    if let Some(type_name) = data_type_name {
        asset_entry = asset_entry.with_data_type_name(type_name);
    }
    Ok(asset_entry)
}

/// The read-only Kind meta label. A data asset reads as its concrete type with
/// the registry kind in parentheses ("WeaponStatsData (Data)"); game data assets
/// register under their concrete type name, so a kind equal to the type collapses
/// to the generic "(Data)" rather than repeating itself. Non-data assets show
/// their bare kind.
fn data_kind_label(kind: &str, data_type_name: Option<&str>) -> String {
    match data_type_name {
        Some(type_name) if type_name == kind => format!("{type_name} (Data)"),
        Some(type_name) => format!("{type_name} ({kind})"),
        None => kind.to_string(),
    }
}

/// The data type's short name for a non-material `.acaciadata` data asset (its
/// `type` header, e.g. `WeaponStatsData`), or `None` for any other asset. Material
/// `.acaciadata` files return `None` here: their type is the shader, owned by the
/// material inspector path, so the shell never mislabels a material as a data type.
fn data_type_name_for_entry(project_dir: &Path, registry_path: &str) -> Option<String> {
    let (type_header, _) = read_data_document(project_dir, registry_path)?;
    (!is_material_type(&type_header)).then_some(type_header)
}

/// If the registry entry resolves to a material `.acaciadata` source file, parse
/// it and build one editable inspector row per descriptor field. The section
/// group is "Material" — deliberately NOT "Asset", which the shell auto-promotes.
/// Any read/parse failure yields no extra rows (the asset stays inspectable).
fn material_inspector_fields(project_dir: &Path, registry_path: &str) -> Vec<InspectorField> {
    let Some((material_type, table)) = read_material_document(project_dir, registry_path) else {
        return Vec::new();
    };
    let Some(descriptors) = material_fields(&material_type) else {
        return Vec::new();
    };

    descriptors
        .iter()
        .map(|descriptor| material_inspector_field(descriptor, &table))
        .collect()
}

/// Read the material source for `registry_path` and return its `type` header plus
/// the parsed TOML table, or `None` if the file is not a known material variant
/// (or cannot be read/parsed).
fn read_material_document(
    project_dir: &Path,
    registry_path: &str,
) -> Option<(String, toml::Table)> {
    let source_path = source_path_from_registry_path(registry_path);
    if !source_path.ends_with(".acaciadata") {
        return None;
    }
    let source_file = resolve_asset_source_file(project_dir, &source_path)
        .ok()
        .flatten()?;
    let text = std::fs::read_to_string(&source_file).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    let material_type = table.get("type").and_then(toml::Value::as_str)?.to_string();
    if material_fields(&material_type).is_none() {
        return None;
    }
    Some((material_type, table))
}

/// Build one editable "Material" inspector row for `descriptor`, reading its
/// current value (if present) out of the parsed material `table`.
fn material_inspector_field(
    descriptor: &MaterialFieldDescriptor,
    table: &toml::Table,
) -> InspectorField {
    let (editor_kind, enum_variants, _editable) = editor_kind_for_field(&descriptor.ty);
    let value = table
        .get(descriptor.key)
        .map(|stored| format_component_toml(&descriptor.ty, stored))
        .unwrap_or_default();
    InspectorField {
        group: "Material".to_string(),
        name: descriptor.label.to_string(),
        value,
        editable: true,
        field_key: descriptor.key.to_string(),
        component: String::new(),
        editor_kind: editor_kind.to_string(),
        enum_variants,
        is_script: false,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        // Material slots use a bare `AssetRef { asset_type: None }`, so this is
        // always `None`; the picker falls back to all assets for them.
        asset_type: asset_type_for_field(&descriptor.ty),
    }
}

/// Section group prefix used for read-only data-asset hint rows. Distinct from
/// any data type name so the row is never mistaken for an editable field group.
const DATA_HINT_GROUP: &str = "Data";

/// If the registry entry resolves to a non-material `.acaciadata` source whose
/// `type` header matches a harvested data schema, build one editable inspector
/// row per schema field (group named after the data type). Mirrors
/// [`material_inspector_fields`] but driven by the build-time
/// [`DataAssetManifest`] rather than a static table.
///
/// Precedence: a material header wins first (the material path already emitted
/// its rows and this returns nothing for it). Only when the file is a
/// `.acaciadata` with a non-material `type` header does this engage. If the
/// header is not in the manifest — the schema was never built, or the type is
/// unknown — it emits a single read-only hint row pointing the user at Build
/// Scripts, so a data asset is never silently un-inspectable.
fn data_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
    manifest: &DataAssetManifest,
) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };

    // Material headers are owned by `material_inspector_fields`; never double up.
    if is_material_type(&type_header) {
        return Vec::new();
    }

    match manifest.lookup(&type_header) {
        Some(schema) => data_schema_inspector_fields(schema, &table),
        None => vec![data_hint_field(&type_header, manifest.is_empty())],
    }
}

/// Read the source for `registry_path` and return its `type` header plus the
/// parsed TOML table, for ANY `.acaciadata` file (material or data). Returns
/// `None` if the file is not a `.acaciadata`, cannot be read/parsed, or carries
/// no `type` header.
fn read_data_document(project_dir: &Path, registry_path: &str) -> Option<(String, toml::Table)> {
    let source_path = source_path_from_registry_path(registry_path);
    if !source_path.ends_with(".acaciadata") {
        return None;
    }
    let source_file = resolve_asset_source_file(project_dir, &source_path)
        .ok()
        .flatten()?;
    let text = std::fs::read_to_string(&source_file).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    let type_header = table.get("type").and_then(toml::Value::as_str)?.to_string();
    Some((type_header, table))
}

/// One editable row per harvested field, grouped under the data type's name.
/// Array fields render read-only (their formatted summary) because the asset
/// edit path has no structural array-mutation callback (see
/// [`set_project_data_field_journaled`]); scalars and enums are fully editable.
fn data_schema_inspector_fields(
    schema: &DataTypeSchema,
    table: &toml::Table,
) -> Vec<InspectorField> {
    schema
        .fields
        .iter()
        .map(|descriptor| data_inspector_field(&schema.name, descriptor, table))
        .collect()
}

/// Build one inspector row for a harvested data field, reading its current value
/// (if present) from the parsed `table`. A field absent from the file renders the
/// type's empty/default value (an empty string for scalars, an empty summary for
/// arrays) so the row is always present and editable to set it.
fn data_inspector_field(
    type_name: &str,
    descriptor: &DataFieldDescriptor,
    table: &toml::Table,
) -> InspectorField {
    use acacia_api_desc::FieldType;

    let (editor_kind, enum_variants, editable) = editor_kind_for_field(&descriptor.ty);
    // Arrays are inline-non-editable here: `editor_kind_for_field` already returns
    // ("none", _, false) for them, so the row is read-only and shows the formatted
    // value. Scalars/enums stay editable.
    let value = match table.get(&descriptor.key) {
        Some(stored) => format_component_toml(&descriptor.ty, stored),
        None => match &descriptor.ty {
            FieldType::Array { .. } => "0".to_string(),
            _ => String::new(),
        },
    };
    InspectorField {
        group: type_name.to_string(),
        name: descriptor.key.clone(),
        value,
        editable,
        field_key: descriptor.key.clone(),
        component: String::new(),
        editor_kind: editor_kind.to_string(),
        enum_variants,
        is_script: false,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        // `AssetRef<T>` fields now appear in the harvested schema, so
        // `asset_type_for_field` pulls the descriptor key (the type argument's
        // short class name) out for the reference picker to filter by kind. Bare
        // refs and non-asset fields yield `None`.
        asset_type: asset_type_for_field(&descriptor.ty),
    }
}

/// A single read-only row shown for a `.acaciadata` data file whose schema is not
/// available: either no manifest was built yet, or the `type` header is unknown
/// to the built manifest. The message tells the user how to get editable rows.
fn data_hint_field(type_header: &str, manifest_empty: bool) -> InspectorField {
    let value = if manifest_empty {
        "Run Build Scripts to edit this data asset.".to_string()
    } else {
        format!("Unknown data type '{type_header}'. Run Build Scripts to refresh the schema.")
    };
    InspectorField::new(DATA_HINT_GROUP, "Schema", value)
}

/// If the registry entry resolves to a sprite/texture or audio source, build one
/// editable "Import" inspector row per import-settings descriptor, showing the
/// EFFECTIVE value (the importer default merged with the sidecar's explicit
/// values — `merge_from` semantics). The section group is "Import"
/// (deliberately NOT "Asset", which the shell auto-promotes); it shares the group
/// with the read-only "State" row. Any read/parse failure yields no extra rows.
fn import_inspector_fields(project_dir: &Path, registry_path: &str) -> Vec<InspectorField> {
    let source_path = source_path_from_registry_path(registry_path);
    let extension = Path::new(&source_path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let Some(import_kind) = import_kind_for_extension(&extension) else {
        return Vec::new();
    };
    let descriptors = match import_kind {
        ImportKind::Sprite => crate::import_fields::sprite_import_fields(),
        ImportKind::Audio => crate::import_fields::audio_import_fields(),
    };

    // The effective value of each field is read out of per-section tables built
    // from the resolved (defaults-merged) settings struct.
    let Some(section_tables) = effective_import_tables(project_dir, &source_path, import_kind)
    else {
        return Vec::new();
    };

    descriptors
        .iter()
        .map(|descriptor| import_inspector_field(descriptor, &section_tables))
        .collect()
}

/// Resolve the effective import settings for a source and serialize them back
/// into one `toml::Table` per [`ImportSection`], so each descriptor's effective
/// value can be read by key. Returns `None` if the source file cannot be located
/// or its sidecar cannot be parsed.
fn effective_import_tables(
    project_dir: &Path,
    source_path: &str,
    import_kind: ImportKind,
) -> Option<EffectiveImportTables> {
    let source_file = resolve_asset_source_file(project_dir, source_path)
        .ok()
        .flatten()?;
    match import_kind {
        ImportKind::Sprite => {
            // Resolve against the importer defaults via the real struct's
            // `merge_from`-based resolver, then serialize the merged sub-structs.
            let settings = SpriteImportSettings::load_for_source(&source_file)
                .ok()?
                .unwrap_or_default();
            let resolved = settings.resolve_for_profile(&PlatformProfile::default().name);
            let texture = toml::Value::try_from(&resolved.texture)
                .ok()
                .and_then(|value| value.as_table().cloned())
                .unwrap_or_default();
            let sprite = toml::Value::try_from(&resolved.sprite)
                .ok()
                .and_then(|value| value.as_table().cloned())
                .unwrap_or_default();
            Some(EffectiveImportTables {
                texture,
                sprite,
                audio_root: toml::Table::new(),
            })
        }
        ImportKind::Audio => {
            let settings = load_audio_import_settings(&source_file)?;
            let audio_root = toml::Value::try_from(&settings)
                .ok()
                .and_then(|value| value.as_table().cloned())
                .unwrap_or_default();
            Some(EffectiveImportTables {
                texture: toml::Table::new(),
                sprite: toml::Table::new(),
                audio_root,
            })
        }
    }
}

/// Effective import settings serialized into one table per section, so each
/// descriptor's value can be looked up by key.
struct EffectiveImportTables {
    texture: toml::Table,
    sprite: toml::Table,
    audio_root: toml::Table,
}

impl EffectiveImportTables {
    fn table(&self, section: ImportSection) -> &toml::Table {
        match section {
            ImportSection::Texture => &self.texture,
            ImportSection::Sprite => &self.sprite,
            ImportSection::AudioRoot => &self.audio_root,
        }
    }
}

/// Read and parse an audio `.audioimport` sidecar next to `source_file`,
/// defaulting to an empty (all-inherited) settings struct when no sidecar is
/// present. Returns `None` only if the sidecar exists but cannot be parsed.
fn load_audio_import_settings(source_file: &Path) -> Option<AudioImportSettings> {
    let sidecar = acacia_import::audio_importer::audio_sidecar_path(source_file)?;
    if !sidecar.exists() {
        return Some(AudioImportSettings::default());
    }
    let text = std::fs::read_to_string(&sidecar).ok()?;
    toml::from_str(&text).ok()
}

/// Build one editable "Import" inspector row for `descriptor`, reading its
/// effective value (if set) out of the descriptor's section table. A field that
/// is `None`/inherited renders as an empty value.
fn import_inspector_field(
    descriptor: &ImportFieldDescriptor,
    tables: &EffectiveImportTables,
) -> InspectorField {
    let (editor_kind, enum_variants, _editable) = editor_kind_for_field(&descriptor.ty);
    let value = tables
        .table(descriptor.section)
        .get(descriptor.key)
        .map(|stored| format_component_toml(&descriptor.ty, stored))
        .unwrap_or_default();
    InspectorField {
        group: "Import".to_string(),
        name: descriptor.label.to_string(),
        value,
        editable: true,
        field_key: descriptor.key.to_string(),
        component: String::new(),
        editor_kind: editor_kind.to_string(),
        enum_variants,
        is_script: false,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        // Import-settings fields are never asset references.
        asset_type: None,
    }
}

fn asset_lifecycle_state(
    project_dir: &Path,
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    scan: AssetLifecycleScan,
) -> Result<AssetLifecycleState, EditorProjectError> {
    let source_path = source_path_from_registry_path(&entry.path);
    let Some(source_file) = resolve_asset_source_file(project_dir, &source_path)? else {
        return Ok(AssetLifecycleState::SourceMissing);
    };

    let active_profile = PlatformProfile::default();
    let Some(manifest_entry) = import_manifest.get_for_profile(entry.id, &active_profile.name)
    else {
        return Ok(AssetLifecycleState::Registered);
    };

    if scan == AssetLifecycleScan::Fast {
        return Ok(AssetLifecycleState::Imported);
    }

    let importers = ImporterRegistry::with_profile(active_profile.clone());
    if !importers.has_importer_for_file(&source_file) {
        return Ok(AssetLifecycleState::Imported);
    }

    let importer = importers.get_for_file(&source_file);
    let input_files = importer.input_files_for(&source_file, project_dir);
    let current_fingerprint = compute_input_fingerprint(
        &source_file,
        &input_files,
        importer.version(),
        &active_profile,
    )?;
    if current_fingerprint == manifest_entry.input_fingerprint {
        Ok(AssetLifecycleState::Imported)
    } else {
        Ok(AssetLifecycleState::ImportStale)
    }
}

fn read_import_manifest(project_dir: &Path) -> Result<ImportManifest, EditorProjectError> {
    for manifest_path in [
        project_dir.join(".acacia-cache/imports/import.manifest"),
        project_dir.join(".acacia-cache/import.manifest"),
    ] {
        if manifest_path.exists() {
            let contents = std::fs::read_to_string(manifest_path)?;
            if let Ok(manifest) = ImportManifest::from_toml(&contents) {
                return Ok(manifest);
            }
        }
    }

    Ok(ImportManifest::new())
}

fn resolve_asset_source_file(
    project_dir: &Path,
    source_path: &str,
) -> Result<Option<PathBuf>, EditorProjectError> {
    let project_root = project_dir.canonicalize()?;
    for candidate in [
        project_dir.join(source_path),
        project_dir.join("assets").join(source_path),
    ] {
        if !candidate.exists() {
            continue;
        }
        let canonical = candidate.canonicalize()?;
        if !canonical.starts_with(&project_root) {
            return Err(EditorProjectError::InvalidAssetPath(
                source_path.to_string(),
            ));
        }
        return Ok(Some(candidate));
    }

    Ok(None)
}

fn source_path_from_registry_path(path: &str) -> String {
    path.split_once('#')
        .map(|(source, _)| source.to_string())
        .unwrap_or_else(|| path.to_string())
}

fn retarget_same_source_asset_path(path: &str, source_path: &str, target_path: &str) -> String {
    if path == source_path {
        return target_path.to_string();
    }

    let suffix = path
        .strip_prefix(source_path)
        .and_then(|value| value.strip_prefix('#'))
        .expect("same-source asset path should start with the source path");
    format!("{target_path}#{suffix}")
}

fn retarget_same_source_asset_entries(
    entries: &mut [RegistryEntry],
    source_path: &str,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    let affected_indices = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            (source_path_from_registry_path(&entry.path) == source_path).then_some(index)
        })
        .collect::<Vec<_>>();
    let updates = affected_indices
        .iter()
        .map(|index| {
            (
                *index,
                retarget_same_source_asset_path(&entries[*index].path, source_path, target_path),
            )
        })
        .collect::<Vec<_>>();

    for (position, (_, new_path)) in updates.iter().enumerate() {
        if updates[..position]
            .iter()
            .any(|(_, existing_path)| existing_path == new_path)
            || entries
                .iter()
                .enumerate()
                .any(|(index, entry)| !affected_indices.contains(&index) && entry.path == *new_path)
        {
            return Err(EditorProjectError::AssetPathExists(new_path.clone()));
        }
    }

    for (index, new_path) in updates {
        entries[index].path = new_path.clone();
        entries[index].key = AssetKey::project(&new_path).ok();
    }

    Ok(())
}

fn remove_asset_entries_for_delete(
    entries: &mut Vec<RegistryEntry>,
    id: AssetId,
    asset_id: &str,
) -> Result<RegistryEntry, EditorProjectError> {
    let removed_entry = entries
        .iter()
        .find(|entry| entry.id == id)
        .cloned()
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(&removed_entry.path);

    if removed_entry.path == source_path {
        entries.retain(|entry| source_path_from_registry_path(&entry.path) != source_path);
    } else {
        entries.retain(|entry| entry.id != id);
    }

    Ok(removed_entry)
}

#[derive(serde::Serialize)]
struct RegistryFileWrite {
    assets: Vec<RegistryEntry>,
}

fn registry_from_entries(entries: Vec<RegistryEntry>) -> Result<AssetRegistry, EditorProjectError> {
    let toml = toml::to_string(&RegistryFileWrite { assets: entries })
        .map_err(acacia_asset::error::AssetRegistryError::from)?;
    Ok(AssetRegistry::from_toml(&toml)?)
}

fn apply_asset_file_moves(
    moves: impl IntoIterator<Item = AssetFileMove>,
) -> Result<(), EditorProjectError> {
    let mut completed = Vec::new();
    for file_move in moves {
        if !file_move.from.exists() {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("asset file {} was not found", file_move.from.display()),
            )));
        }
        if file_move.to.exists() {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::AssetPathExists(
                file_move.to.display().to_string(),
            ));
        }
        if let Some(parent) = file_move.to.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                rollback_asset_file_moves(&completed);
                return Err(EditorProjectError::Io(err));
            }
        }
        if let Err(err) = std::fs::rename(&file_move.from, &file_move.to) {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::Io(err));
        }
        completed.push(file_move);
    }
    Ok(())
}

fn rollback_asset_file_moves(completed: &[AssetFileMove]) {
    for file_move in completed.iter().rev() {
        let _ = std::fs::rename(&file_move.to, &file_move.from);
    }
}

fn write_project_file_atomically(path: &Path, contents: &[u8]) -> Result<(), EditorProjectError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));

    match std::fs::write(&tmp_path, contents).and_then(|_| std::fs::rename(&tmp_path, path)) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(tmp_path);
            Err(EditorProjectError::Io(err))
        }
    }
}

fn editor_asset_trash_file(project_dir: &Path, entry: &RegistryEntry) -> PathBuf {
    project_dir.join(".acacia-cache/editor-trash").join(format!(
        "{}-{}",
        entry.id,
        asset_name(&entry.path)
    ))
}

fn open_project_dir_from_state(state: &EditorState) -> Result<PathBuf, EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }

    Ok(PathBuf::from(state.project_path()))
}

fn parse_asset_id(asset_id: &str) -> Result<AssetId, EditorProjectError> {
    asset_id
        .parse::<AssetId>()
        .map_err(|_| EditorProjectError::AssetNotFound(asset_id.to_string()))
}

fn normalize_project_relative_path(path: &str) -> Result<String, EditorProjectError> {
    let value = path.trim().replace('\\', "/");
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(EditorProjectError::InvalidProjectRelativePath(value));
    }

    let normalized = normalize_relative_components(&value)
        .ok_or_else(|| EditorProjectError::InvalidProjectRelativePath(value.clone()))?;
    if normalized
        .split('/')
        .next()
        .is_some_and(|part| part.ends_with(':'))
    {
        return Err(EditorProjectError::InvalidProjectRelativePath(value));
    }
    Ok(normalized)
}

fn existing_project_relative_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, PathBuf), EditorProjectError> {
    let normalized = normalize_project_relative_path(relative_path)?;
    let candidate = project_dir.join(&normalized);
    let project_root = project_dir.canonicalize()?;
    let target = candidate.canonicalize()?;
    if !target.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidProjectRelativePath(normalized));
    }
    Ok((normalized, candidate))
}

fn writable_project_relative_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, PathBuf), EditorProjectError> {
    let normalized = normalize_project_relative_path(relative_path)?;
    let candidate = project_dir.join(&normalized);
    let project_root = project_dir.canonicalize()?;
    let target = match candidate.canonicalize() {
        Ok(target) => target,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            canonical_existing_parent(&candidate, &normalized)?
        }
        Err(err) => return Err(EditorProjectError::Io(err)),
    };
    if !target.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidProjectRelativePath(normalized));
    }
    Ok((normalized, candidate))
}

fn canonical_existing_parent(
    candidate: &Path,
    normalized: &str,
) -> Result<PathBuf, EditorProjectError> {
    let mut parent = candidate
        .parent()
        .ok_or_else(|| EditorProjectError::InvalidProjectRelativePath(normalized.to_string()))?;
    loop {
        match parent.canonicalize() {
            Ok(path) => return Ok(path),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                parent = parent.parent().ok_or_else(|| {
                    EditorProjectError::InvalidProjectRelativePath(normalized.to_string())
                })?;
            }
            Err(err) => return Err(EditorProjectError::Io(err)),
        }
    }
}

fn normalize_asset_path(path: &str) -> Result<String, EditorProjectError> {
    let value = path.trim().replace('\\', "/");
    if value.is_empty() {
        return Err(EditorProjectError::EmptyAssetPath);
    }
    if value.chars().any(char::is_control) {
        return Err(EditorProjectError::InvalidAssetPath(value));
    }

    let normalized = normalize_relative_components(&value)
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(value.clone()))?;
    if normalized
        .split('/')
        .next()
        .is_some_and(|part| part.ends_with(':'))
    {
        return Err(EditorProjectError::InvalidAssetPath(value));
    }
    AssetKey::project(&normalized).map_err(|_| EditorProjectError::InvalidAssetPath(value))?;
    Ok(normalized)
}

fn normalize_asset_labels(labels: Vec<String>) -> Vec<String> {
    let mut labels = labels
        .into_iter()
        .map(|label| label.trim().to_string())
        .filter(|label| !label.is_empty())
        .collect::<Vec<_>>();
    labels.sort();
    labels.dedup();
    labels
}

fn normalize_asset_file_name(name: &str) -> Result<String, EditorProjectError> {
    let value = name.trim();
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.chars().any(char::is_control)
        || value.ends_with(':')
    {
        return Err(EditorProjectError::InvalidAssetPath(value.to_string()));
    }
    Ok(value.to_string())
}

fn normalize_script_class_name(value: &str) -> Result<String, EditorProjectError> {
    let value = value.trim();
    let value = value.strip_suffix(".cs").unwrap_or(value);
    if !is_valid_csharp_identifier(value) {
        return Err(EditorProjectError::InvalidScriptName(value.to_string()));
    }
    Ok(value.to_string())
}

fn is_valid_csharp_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return false;
    }
    chars.all(|value| value == '_' || value.is_ascii_alphanumeric()) && !is_csharp_keyword(value)
}

fn project_script_namespace(project_name: &str) -> String {
    let namespace = pascal_case(project_name);
    if is_valid_csharp_identifier(&namespace) {
        namespace
    } else {
        format!("Acacia{namespace}")
    }
}

fn pascal_case(value: &str) -> String {
    let mut out = String::new();
    for part in value
        .split(|value: char| !value.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
    {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        "AcaciaProject".to_string()
    } else {
        out
    }
}

fn script_template(namespace: &str, class_name: &str) -> String {
    format!(
        r#"using Acacia.Engine;

namespace {namespace}.Scripts;

public class {class_name} : AcaciaScript, IStart, IUpdate
{{
    public void Start()
    {{
    }}

    public void Update()
    {{
    }}
}}
"#
    )
}

fn write_directory_build_props_if_available(project_dir: &Path) -> Result<(), EditorProjectError> {
    let Some(paths) = resolve_engine_paths() else {
        return Ok(());
    };
    scaffold::generate_directory_build_props(project_dir, &paths)?;
    Ok(())
}

fn refresh_directory_build_props(project_dir: &Path) -> Result<(), EditorProjectError> {
    if let Some(paths) = resolve_engine_paths() {
        scaffold::generate_directory_build_props(project_dir, &paths)?;
        return Ok(());
    }
    if project_dir.join("Directory.Build.props").exists() {
        return Ok(());
    }
    Err(EditorProjectError::EnginePathsUnavailable)
}

fn resolve_engine_paths() -> Option<scaffold::EnginePaths> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        candidates.push(PathBuf::from(dir));
    }

    let workspace_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf);
    if let Some(workspace) = workspace_path {
        candidates.push(workspace.join("dotnet/Acacia/Engine/bin/Debug/net10.0"));
        candidates.push(workspace.join("dotnet/Acacia/SourceGenerator/bin/Debug/netstandard2.0"));
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe
            .parent()
            .and_then(Path::parent)
            .map(|path| path.join("lib/dotnet"))
        {
            candidates.push(dir);
        }
    }

    let engine_dll = candidates
        .iter()
        .map(|candidate| candidate.join("Acacia.Engine.dll"))
        .find(|path| path.exists())?;

    let source_generator_dll = candidates.iter().find_map(|candidate| {
        [
            candidate.join("Acacia.SourceGenerator.dll"),
            candidate.join("analyzers/Acacia.SourceGenerator.dll"),
        ]
        .into_iter()
        .find(|path| path.exists())
    });

    Some(scaffold::EnginePaths {
        engine_dll,
        source_generator_dll,
    })
}

fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    cancel: &BuildCancelHandle,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let assembly = output_dir.join(format!("{}.dll", managed_assembly_name(csproj)));
    if !assembly.exists() {
        return Err(EditorProjectError::DotnetBuildFailed(format!(
            "compiled script assembly {} was not found",
            assembly.display()
        )));
    }

    let scanner_project = workspace_root().join("dotnet/Acacia/FieldScanner/FieldScanner.csproj");
    if !scanner_project.exists() {
        return Err(EditorProjectError::FieldScannerUnavailable(
            scanner_project.display().to_string(),
        ));
    }

    std::fs::create_dir_all(field_scan_output_dir)?;
    let mut command = Command::new("dotnet");
    command
        .arg("run")
        .arg("--project")
        .arg(&scanner_project)
        .arg("--")
        .arg("--assembly")
        .arg(&assembly)
        .arg("--rust-output")
        .arg(field_scan_output_dir)
        .arg("--bin-output")
        .arg(output_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::FieldScannerFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

fn managed_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn is_csharp_keyword(value: &str) -> bool {
    matches!(
        value,
        "abstract"
            | "as"
            | "base"
            | "bool"
            | "break"
            | "byte"
            | "case"
            | "catch"
            | "char"
            | "checked"
            | "class"
            | "const"
            | "continue"
            | "decimal"
            | "default"
            | "delegate"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "event"
            | "explicit"
            | "extern"
            | "false"
            | "finally"
            | "fixed"
            | "float"
            | "for"
            | "foreach"
            | "goto"
            | "if"
            | "implicit"
            | "in"
            | "int"
            | "interface"
            | "internal"
            | "is"
            | "lock"
            | "long"
            | "namespace"
            | "new"
            | "null"
            | "object"
            | "operator"
            | "out"
            | "override"
            | "params"
            | "private"
            | "protected"
            | "public"
            | "readonly"
            | "ref"
            | "return"
            | "sbyte"
            | "sealed"
            | "short"
            | "sizeof"
            | "stackalloc"
            | "static"
            | "string"
            | "struct"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "uint"
            | "ulong"
            | "unchecked"
            | "unsafe"
            | "ushort"
            | "using"
            | "virtual"
            | "void"
            | "volatile"
            | "while"
    )
}

fn normalize_relative_components(value: &str) -> Option<String> {
    let mut parts = Vec::new();
    for component in Path::new(value).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    (!parts.is_empty()).then(|| parts.join("/"))
}

fn asset_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(path)
        .to_string()
}

fn infer_asset_kind(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
    {
        "acacia" => "Node File",
        "acacia-material" => "Material",
        "acaciadata" => "Data",
        "cs" => "Script",
        "csproj" => "Script Project",
        "sln" => "Solution",
        _ => "Asset",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::EditorStateError;
    use acacia_asset::ManifestEntry;
    use acacia_node::{NodeHeader, NodeSettings};
    use uuid::Uuid;

    #[test]
    fn player_build_args_maps_options_to_cli_flags() {
        // Defaults: dev profile, host target, not headless.
        assert_eq!(
            player_build_args("/proj", &PlayerBuildOptions::default()),
            vec!["build", "--project", "/proj", "--profile", "dev"],
        );

        // Every option set maps to its flag, in order.
        let full = player_build_args(
            "/proj",
            &PlayerBuildOptions {
                profile: "release".to_string(),
                target: Some("linux".to_string()),
                headless: true,
            },
        );
        assert_eq!(
            full,
            vec![
                "build",
                "--project",
                "/proj",
                "--profile",
                "release",
                "--target",
                "linux",
                "--headless",
            ],
        );
    }

    fn input_fingerprint_for_source(project_dir: &Path, source_file: &Path) -> String {
        let active_profile = PlatformProfile::default();
        let importers = ImporterRegistry::with_profile(active_profile.clone());
        let importer = importers.get_for_file(source_file);
        let input_files = importer.input_files_for(source_file, project_dir);
        compute_input_fingerprint(
            source_file,
            &input_files,
            importer.version(),
            &active_profile,
        )
        .unwrap()
    }

    #[test]
    fn open_created_project_populates_scene_and_assets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let snapshot = state.snapshot();

        assert_eq!(snapshot.project_name, "sample-project");
        assert_eq!(snapshot.project_path, project_dir.display().to_string());
        assert_eq!(snapshot.scene_nodes.len(), 1);
        assert!(!snapshot.assets.is_empty());
        assert_eq!(snapshot.viewport_status, "Loaded startup world: main");
    }

    #[test]
    fn open_accepts_manifest_path() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        scaffold::create_project(
            &project_dir,
            "sample-project",
            scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let mut state = EditorState::default();

        let info = open_project_into_state(&mut state, project_dir.join("acacia.toml")).unwrap();

        assert_eq!(state.snapshot().project_name, "sample-project");
        assert_eq!(info.project_dir, project_dir);
    }

    #[test]
    fn script_manifest_console_level_is_info_without_scripts() {
        let err = EditorProjectError::BehaviorManifestUnavailable("missing".to_string());
        assert_eq!(
            script_manifest_console_level(false, &err),
            ConsoleLevel::Info
        );
    }

    #[test]
    fn script_manifest_console_level_is_warn_with_scripts() {
        let err = EditorProjectError::BehaviorManifestUnavailable("missing".to_string());
        assert_eq!(
            script_manifest_console_level(true, &err),
            ConsoleLevel::Warn
        );
    }

    #[test]
    fn script_manifest_console_level_is_error_for_other_variants() {
        let invalid = EditorProjectError::BehaviorManifestInvalid("bad json".to_string());
        assert_eq!(
            script_manifest_console_level(true, &invalid),
            ConsoleLevel::Error
        );
        assert_eq!(
            script_manifest_console_level(false, &invalid),
            ConsoleLevel::Error
        );
    }

    fn open_first_project(project_dir: &Path) -> EditorState {
        let mut state = EditorState::default();
        open_project_into_state(&mut state, project_dir).unwrap();
        state
    }

    fn scripting_console_levels(state: &EditorState) -> Vec<ConsoleLevel> {
        state
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.source == "scripting")
            .map(|entry| entry.level)
            .collect()
    }

    #[test]
    fn open_fresh_project_with_scripts_reports_manifest_as_warning() {
        // A freshly scaffolded project ships SampleBehaviour.cs but has never run
        // Build Scripts, so the manifest is missing. That is actionable but not a
        // fault: the console line should be a warning, never an error.
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        scaffold::create_project(
            &project_dir,
            "sample-project",
            scaffold::ScaffoldOptions::default(),
        )
        .unwrap();

        let state = open_first_project(&project_dir);

        assert!(
            state
                .snapshot()
                .assets
                .iter()
                .any(|asset| asset.kind == "Script"),
            "fresh scaffold should register at least one Script asset",
        );
        let levels = scripting_console_levels(&state);
        assert!(
            levels.contains(&ConsoleLevel::Warn),
            "expected a Warn scripting entry, got {levels:?}",
        );
        assert!(
            !levels.contains(&ConsoleLevel::Error),
            "manifest-missing must not be reported as an error, got {levels:?}",
        );
    }

    #[test]
    fn open_fresh_project_without_scripts_reports_manifest_as_info() {
        // Remove the scaffold's C# sources before the first open so the asset
        // registry never registers a Script asset. With no scripts, the missing
        // manifest is purely informational.
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        scaffold::create_project(
            &project_dir,
            "sample-project",
            scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        for entry in walk_cs_files(&project_dir.join("assets")) {
            std::fs::remove_file(&entry).unwrap();
        }

        let state = open_first_project(&project_dir);

        assert!(
            !state
                .snapshot()
                .assets
                .iter()
                .any(|asset| asset.kind == "Script"),
            "no .cs files should leave the registry without Script assets",
        );
        let levels = scripting_console_levels(&state);
        assert!(
            levels.contains(&ConsoleLevel::Info),
            "expected an Info scripting entry, got {levels:?}",
        );
        assert!(
            !levels.contains(&ConsoleLevel::Error) && !levels.contains(&ConsoleLevel::Warn),
            "no-scripts manifest-missing must stay informational, got {levels:?}",
        );
    }

    fn walk_cs_files(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    out.extend(walk_cs_files(&path));
                } else if path.extension().and_then(|e| e.to_str()) == Some("cs") {
                    out.push(path);
                }
            }
        }
        out
    }

    #[test]
    fn open_rejects_startup_scene_outside_project() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        scaffold::create_project(
            &project_dir,
            "sample-project",
            scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"[project]
name = "sample-project"

[build]
startup_scene = "../outside.acacia"
"#,
        )
        .unwrap();
        let mut state = EditorState::default();

        let result = open_project_into_state(&mut state, &project_dir);

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidProjectRelativePath(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn open_rejects_startup_scene_symlink_outside_project() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        scaffold::create_project(
            &project_dir,
            "sample-project",
            scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let outside_scene = temp.path().join("outside.acacia");
        std::fs::write(&outside_scene, "outside").unwrap();
        std::os::unix::fs::symlink(
            &outside_scene,
            project_dir.join("assets/scenes/outside-link.acacia"),
        )
        .unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"[project]
name = "sample-project"

[build]
startup_scene = "assets/scenes/outside-link.acacia"
"#,
        )
        .unwrap();
        let mut state = EditorState::default();

        let result = open_project_into_state(&mut state, &project_dir);

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidProjectRelativePath(_))
        ));
    }

    #[test]
    fn create_rejects_manifest_path() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();

        let result = create_project_into_state(
            &mut state,
            temp.path().join("acacia.toml"),
            ProjectTemplate::Default,
        );

        assert!(matches!(result, Err(EditorProjectError::InvalidPath(_))));
    }

    #[test]
    fn create_default_template_scaffolds_csharp_scripts() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("DefaultGame");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        assert!(
            project_dir
                .join("assets/scripts/DefaultGame.csproj")
                .exists(),
            "Default template must scaffold a .csproj"
        );
        assert!(
            project_dir
                .join("assets/scripts/SampleBehaviour.cs")
                .exists(),
            "Default template must scaffold SampleBehaviour.cs"
        );
    }

    #[test]
    fn create_2d_template_skips_csharp_scripts() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("TwoDGame");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Game2D).unwrap();

        assert!(
            !project_dir.join("assets/scripts/TwoDGame.csproj").exists(),
            "2D template must not scaffold a .csproj"
        );
        assert!(
            !project_dir
                .join("assets/scripts/SampleBehaviour.cs")
                .exists(),
            "2D template must not scaffold SampleBehaviour.cs"
        );
        // The 2D manifest opts into the 2D plugin group so the project still
        // opens cleanly after scaffolding.
        assert_eq!(state.snapshot().project_name, "TwoDGame");
    }

    #[test]
    fn save_project_scene_persists_node_edits() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let root_id = state.snapshot().scene_nodes[0].id.clone();
        state.select_node(&root_id);
        state.rename_selected_node("Player").unwrap();
        save_project_scene_from_state(&state).unwrap();

        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();

        assert_eq!(reopened.snapshot().scene_nodes[0].name, "Player");
    }

    #[test]
    fn save_project_scene_rejects_missing_roots() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        state.set_scene_nodes(vec![]);
        let result = save_project_scene_from_state(&state);

        assert!(matches!(
            result,
            Err(EditorProjectError::State(
                EditorStateError::InvalidRootCount(0)
            ))
        ));
    }

    #[test]
    fn save_project_scene_rejects_escaped_scene_document_path() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: "Escaped Scene".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        };
        state.set_scene_document("../outside.acacia", &header);
        let result = save_project_scene_from_state(&state);

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidProjectRelativePath(_))
        ));
        assert!(!temp.path().join("outside.acacia").exists());
    }

    #[cfg(unix)]
    #[test]
    fn save_project_scene_rejects_symlink_scene_document_path() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let outside_scene = temp.path().join("outside.acacia");
        std::fs::write(&outside_scene, "outside").unwrap();
        std::os::unix::fs::symlink(
            &outside_scene,
            project_dir.join("assets/scenes/outside-link.acacia"),
        )
        .unwrap();
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: "Escaped Scene".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        };
        state.set_scene_document("assets/scenes/outside-link.acacia", &header);
        let result = save_project_scene_from_state(&state);

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidProjectRelativePath(_))
        ));
        assert_eq!(std::fs::read_to_string(outside_scene).unwrap(), "outside");
    }

    #[test]
    fn register_refresh_and_delete_project_asset_update_registry() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        let registered = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap();

        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();
        assert!(reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.prefab"));

        delete_project_asset(&mut reopened, &registered.id).unwrap();
        refresh_project_assets(&mut reopened).unwrap();

        assert!(!reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.prefab"));
    }

    #[test]
    fn register_project_asset_rejects_outside_paths() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let result = register_project_asset(&mut state, "../outside.asset");

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidAssetPath(_))
        ));
    }

    #[test]
    fn register_project_asset_rejects_registry_unreadable_paths() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        assert!(matches!(
            register_project_asset(&mut state, "assets/.."),
            Err(EditorProjectError::InvalidAssetPath(_))
        ));
        assert!(matches!(
            register_project_asset(&mut state, "bad\u{7}path.asset"),
            Err(EditorProjectError::InvalidAssetPath(_))
        ));

        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();
    }

    #[test]
    fn register_project_asset_normalizes_dot_prefixes_without_escape() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        register_project_asset(&mut state, ".//foo.png").unwrap();
        register_project_asset(&mut state, ".///bar.png").unwrap();
        let snapshot = state.snapshot();

        assert!(snapshot.assets.iter().any(|asset| asset.path == "foo.png"));
        assert!(snapshot.assets.iter().any(|asset| asset.path == "bar.png"));
        assert!(!snapshot
            .assets
            .iter()
            .any(|asset| asset.path.starts_with('/')));
    }

    #[test]
    fn register_project_asset_rejects_absolute_like_prefixes() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        assert!(matches!(
            register_project_asset(&mut state, "/tmp/foo.png"),
            Err(EditorProjectError::InvalidAssetPath(_))
        ));
        assert!(matches!(
            register_project_asset(&mut state, "C:/foo.png"),
            Err(EditorProjectError::InvalidAssetPath(_))
        ));
    }

    #[test]
    fn delete_selected_project_asset_clears_stale_selection_status() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap()
            .id
            .clone();

        state.select_asset(&asset_id);
        delete_project_asset(&mut state, &asset_id).unwrap();
        let snapshot = state.snapshot();

        assert!(snapshot.selected_asset_id.is_empty());
        assert_eq!(snapshot.viewport_status, "Asset selection cleared.");
    }

    #[test]
    fn get_project_asset_by_path_uses_normalized_registry_path() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        register_project_asset(&mut state, ".//assets/custom/player.prefab").unwrap();
        let asset = get_project_asset_by_path(&state, "assets/custom/player.prefab")
            .unwrap()
            .unwrap();

        assert_eq!(asset.path, "assets/custom/player.prefab");
        assert_eq!(asset.name, "player.prefab");
    }

    #[test]
    fn project_assets_report_import_lifecycle_state() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        let asset_path = project_dir.join("assets/custom/player.txt");
        std::fs::write(&asset_path, "prefab-v1").unwrap();
        register_project_asset(&mut state, "assets/custom/player.txt").unwrap();

        let registered = get_project_asset_by_path(&state, "assets/custom/player.txt")
            .unwrap()
            .unwrap();
        assert_eq!(registered.lifecycle_state, AssetLifecycleState::Registered);
        assert!(registered.inspector_fields.iter().any(|field| {
            field.group == "Import" && field.name == "State" && field.value == "Registered"
        }));

        let mut manifest = ImportManifest::new();
        manifest.update(ManifestEntry {
            asset_id: registered.id.parse().unwrap(),
            profile_name: "desktop".to_string(),
            input_fingerprint: input_fingerprint_for_source(&project_dir, &asset_path),
            output_hash: "cached-prefab-v1".to_string(),
            dependencies: Vec::new(),
        });
        std::fs::create_dir_all(project_dir.join(".acacia-cache")).unwrap();
        std::fs::write(
            project_dir.join(".acacia-cache/import.manifest"),
            manifest.to_toml().unwrap(),
        )
        .unwrap();

        refresh_project_assets(&mut state).unwrap();
        let imported = get_project_asset_by_path(&state, "assets/custom/player.txt")
            .unwrap()
            .unwrap();
        assert_eq!(imported.lifecycle_state, AssetLifecycleState::Imported);

        std::fs::write(&asset_path, "prefab-v2").unwrap();
        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();
        let fast_loaded = get_project_asset_by_path(&reopened, "assets/custom/player.txt")
            .unwrap()
            .unwrap();
        assert_eq!(fast_loaded.lifecycle_state, AssetLifecycleState::Imported);

        refresh_project_assets(&mut state).unwrap();
        let stale = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.txt")
            .unwrap()
            .clone();
        assert_eq!(stale.lifecycle_state, AssetLifecycleState::ImportStale);

        std::fs::remove_file(asset_path).unwrap();
        refresh_project_assets(&mut state).unwrap();
        let missing = get_project_asset_by_path(&state, "assets/custom/player.txt")
            .unwrap()
            .unwrap();
        assert_eq!(missing.lifecycle_state, AssetLifecycleState::SourceMissing);
    }

    #[test]
    fn project_assets_prefer_imports_manifest_over_legacy_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        let asset_path = project_dir.join("assets/custom/player.txt");
        std::fs::write(&asset_path, "prefab-v1").unwrap();
        register_project_asset(&mut state, "assets/custom/player.txt").unwrap();
        let registered = get_project_asset_by_path(&state, "assets/custom/player.txt")
            .unwrap()
            .unwrap();

        let mut legacy_manifest = ImportManifest::new();
        legacy_manifest.update(ManifestEntry {
            asset_id: registered.id.parse().unwrap(),
            profile_name: "desktop".to_string(),
            input_fingerprint: "stale-fingerprint".to_string(),
            output_hash: "legacy-output".to_string(),
            dependencies: Vec::new(),
        });
        let mut imports_manifest = ImportManifest::new();
        imports_manifest.update(ManifestEntry {
            asset_id: registered.id.parse().unwrap(),
            profile_name: "desktop".to_string(),
            input_fingerprint: input_fingerprint_for_source(&project_dir, &asset_path),
            output_hash: "new-output".to_string(),
            dependencies: Vec::new(),
        });
        std::fs::create_dir_all(project_dir.join(".acacia-cache/imports")).unwrap();
        std::fs::write(
            project_dir.join(".acacia-cache/import.manifest"),
            legacy_manifest.to_toml().unwrap(),
        )
        .unwrap();
        std::fs::write(
            project_dir.join(".acacia-cache/imports/import.manifest"),
            imports_manifest.to_toml().unwrap(),
        )
        .unwrap();

        refresh_project_assets(&mut state).unwrap();
        let asset = get_project_asset_by_path(&state, "assets/custom/player.txt")
            .unwrap()
            .unwrap();

        assert_eq!(asset.lifecycle_state, AssetLifecycleState::Imported);
    }

    #[cfg(unix)]
    #[test]
    fn import_project_asset_rejects_symlink_source_outside_project() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let outside = temp.path().join("outside.txt");
        std::fs::write(&outside, "outside").unwrap();
        std::os::unix::fs::symlink(&outside, project_dir.join("assets/outside-link.txt")).unwrap();

        let result = import_project_asset(&mut state, "assets/outside-link.txt", false);

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidAssetPath(_))
        ));
    }

    #[test]
    fn reimport_stale_project_assets_deduplicates_subasset_sources() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let asset_path = project_dir.join("assets/custom/multi.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "v1").unwrap();
        let primary_id = AssetId::new();
        let subasset_id = AssetId::new();
        let registry = registry_from_entries(vec![
            RegistryEntry {
                id: primary_id,
                path: "assets/custom/multi.txt".to_string(),
                key: AssetKey::project("assets/custom/multi.txt").ok(),
                type_name: Some("TextAsset".to_string()),
                labels: Vec::new(),
                file_id: None,
            },
            RegistryEntry {
                id: subasset_id,
                path: "assets/custom/multi.txt#child".to_string(),
                key: AssetKey::project("assets/custom/multi.txt#child").ok(),
                type_name: Some("SubAsset".to_string()),
                labels: Vec::new(),
                file_id: None,
            },
        ])
        .unwrap();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
        let mut manifest = ImportManifest::new();
        for asset_id in [primary_id, subasset_id] {
            manifest.update(ManifestEntry {
                asset_id,
                profile_name: "desktop".to_string(),
                input_fingerprint: "stale-fingerprint".to_string(),
                output_hash: "old-output".to_string(),
                dependencies: Vec::new(),
            });
        }
        std::fs::create_dir_all(project_dir.join(".acacia-cache/imports")).unwrap();
        std::fs::write(
            project_dir.join(".acacia-cache/imports/import.manifest"),
            manifest.to_toml().unwrap(),
        )
        .unwrap();
        refresh_project_assets(&mut state).unwrap();

        let imported = reimport_stale_project_assets(&mut state).unwrap();

        assert_eq!(imported.len(), 1);
    }

    #[test]
    fn project_assets_resolve_import_pipeline_relative_paths() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::write(project_dir.join("assets/player.prefab"), "prefab").unwrap();
        register_project_asset(&mut state, "player.prefab").unwrap();

        let asset = get_project_asset_by_path(&state, "player.prefab")
            .unwrap()
            .unwrap();

        assert_eq!(asset.lifecycle_state, AssetLifecycleState::Registered);
    }

    #[test]
    fn import_project_asset_supports_forced_importer_selection() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let asset_path = project_dir.join("assets/custom/forced.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "forced").unwrap();

        let outcome = import_project_asset_with_options(
            &mut state,
            "assets/custom/forced.txt",
            ProjectImportOptions::new(false).with_importer("copy"),
        )
        .unwrap();

        assert_eq!(outcome.importer_id, "copy");
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/forced.txt"
                && asset.lifecycle_state == AssetLifecycleState::Imported));
    }

    #[test]
    fn import_project_asset_rejects_unsupported_extension_without_registry_entry() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let asset_path = project_dir.join("assets/custom/unsupported.binpack");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "unsupported").unwrap();

        let result = import_project_asset(&mut state, "assets/custom/unsupported.binpack", false);

        assert!(matches!(
            result,
            Err(EditorProjectError::AssetRegistry(
                acacia_asset::AssetRegistryError::Import(_)
            ))
        ));
        let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
        assert!(registry
            .lookup_by_path("assets/custom/unsupported.binpack")
            .is_none());
    }

    #[test]
    fn project_open_ignores_malformed_import_manifest_cache() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        scaffold::create_project(
            &project_dir,
            "sample-project",
            scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        std::fs::write(
            project_dir.join(".acacia-cache/import.manifest"),
            "not = [toml",
        )
        .unwrap();
        let mut state = EditorState::default();

        open_project_into_state(&mut state, &project_dir).unwrap();

        assert_eq!(state.snapshot().project_name, "sample-project");
    }

    #[test]
    fn move_project_asset_moves_file_and_updates_registry() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(project_dir.join("assets/custom/player.prefab"), "prefab").unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap()
            .id
            .clone();

        move_project_asset(&mut state, &asset_id, "assets/custom/enemy.prefab").unwrap();

        assert!(!project_dir.join("assets/custom/player.prefab").exists());
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/custom/enemy.prefab")).unwrap(),
            "prefab"
        );
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/enemy.prefab"));

        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();
        assert!(reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/enemy.prefab"));
    }

    #[test]
    fn move_project_asset_updates_same_source_subassets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let asset_path = project_dir.join("assets/custom/multi.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "multi").unwrap();
        let primary_id = AssetId::new();
        let subasset_id = AssetId::new();
        let registry = registry_from_entries(vec![
            RegistryEntry {
                id: primary_id,
                path: "assets/custom/multi.txt".to_string(),
                key: AssetKey::project("assets/custom/multi.txt").ok(),
                type_name: Some("TextAsset".to_string()),
                labels: Vec::new(),
                file_id: None,
            },
            RegistryEntry {
                id: subasset_id,
                path: "assets/custom/multi.txt#child".to_string(),
                key: AssetKey::project("assets/custom/multi.txt#child").ok(),
                type_name: Some("GeneratedTextAsset".to_string()),
                labels: Vec::new(),
                file_id: None,
            },
        ])
        .unwrap();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
        refresh_project_assets(&mut state).unwrap();

        move_project_asset_journaled(
            &mut state,
            &primary_id.to_string(),
            "assets/custom/renamed.txt",
        )
        .unwrap();

        assert!(!project_dir.join("assets/custom/multi.txt").exists());
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/custom/renamed.txt")).unwrap(),
            "multi"
        );
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/renamed.txt"));
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/renamed.txt#child"));
        assert!(!state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/multi.txt#child"));
    }

    #[test]
    fn move_project_asset_creates_missing_target_folders() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(project_dir.join("assets/custom/player.prefab"), "prefab").unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap()
            .id
            .clone();

        move_project_asset(&mut state, &asset_id, "assets/new-folder/enemy.prefab").unwrap();

        assert!(!project_dir.join("assets/custom/player.prefab").exists());
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/new-folder/enemy.prefab")).unwrap(),
            "prefab"
        );
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/new-folder/enemy.prefab"));
    }

    #[test]
    fn move_project_asset_rejects_duplicate_target() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(project_dir.join("assets/custom/player.prefab"), "player").unwrap();
        std::fs::write(project_dir.join("assets/custom/enemy.prefab"), "enemy").unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        register_project_asset(&mut state, "assets/custom/enemy.prefab").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap()
            .id
            .clone();

        let result = move_project_asset(&mut state, &asset_id, "assets/custom/enemy.prefab");

        assert!(matches!(
            result,
            Err(EditorProjectError::AssetPathExists(_))
        ));
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/custom/player.prefab")).unwrap(),
            "player"
        );
    }

    #[test]
    fn asset_file_move_batch_rolls_back_completed_moves_on_failure() {
        let temp = tempfile::tempdir().unwrap();
        let first_source = temp.path().join("first.txt");
        let first_target = temp.path().join("moved/first.txt");
        let second_source = temp.path().join("second.txt");
        let second_target = temp.path().join("existing.txt");
        std::fs::write(&first_source, "first").unwrap();
        std::fs::write(&second_source, "second").unwrap();
        std::fs::write(&second_target, "existing").unwrap();

        let result = apply_asset_file_moves([
            AssetFileMove {
                from: first_source.clone(),
                to: first_target.clone(),
            },
            AssetFileMove {
                from: second_source.clone(),
                to: second_target.clone(),
            },
        ]);

        assert!(matches!(
            result,
            Err(EditorProjectError::AssetPathExists(_))
        ));
        assert_eq!(std::fs::read_to_string(&first_source).unwrap(), "first");
        assert!(!first_target.exists());
        assert_eq!(std::fs::read_to_string(&second_source).unwrap(), "second");
        assert_eq!(std::fs::read_to_string(&second_target).unwrap(), "existing");
    }

    #[test]
    fn rename_project_asset_keeps_parent_folder() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(project_dir.join("assets/custom/player.prefab"), "prefab").unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap()
            .id
            .clone();

        rename_project_asset(&mut state, &asset_id, "hero.prefab").unwrap();

        assert!(project_dir.join("assets/custom/hero.prefab").exists());
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/hero.prefab"));
    }

    #[test]
    fn delete_project_asset_removes_file_when_present() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(project_dir.join("assets/custom/player.prefab"), "prefab").unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap()
            .id
            .clone();

        delete_project_asset(&mut state, &asset_id).unwrap();

        assert!(!project_dir.join("assets/custom/player.prefab").exists());
        assert!(
            get_project_asset_by_path(&state, "assets/custom/player.prefab")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn delete_project_asset_removes_same_source_subassets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let asset_path = project_dir.join("assets/custom/multi.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "multi").unwrap();
        let primary_id = AssetId::new();
        let subasset_id = AssetId::new();
        let registry = registry_from_entries(vec![
            RegistryEntry {
                id: primary_id,
                path: "assets/custom/multi.txt".to_string(),
                key: AssetKey::project("assets/custom/multi.txt").ok(),
                type_name: Some("TextAsset".to_string()),
                labels: Vec::new(),
                file_id: None,
            },
            RegistryEntry {
                id: subasset_id,
                path: "assets/custom/multi.txt#child".to_string(),
                key: AssetKey::project("assets/custom/multi.txt#child").ok(),
                type_name: Some("GeneratedTextAsset".to_string()),
                labels: Vec::new(),
                file_id: None,
            },
        ])
        .unwrap();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
        refresh_project_assets(&mut state).unwrap();

        let operation =
            delete_project_asset_journaled(&mut state, &primary_id.to_string()).unwrap();

        assert!(!asset_path.exists());
        assert!(!state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/multi.txt"));
        assert!(!state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/multi.txt#child"));

        operation.undo().unwrap();
        let reopened_registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
        let paths = reopened_registry
            .all_entries()
            .iter()
            .map(|entry| entry.path.as_str())
            .collect::<Vec<_>>();
        assert!(asset_path.exists());
        assert!(paths.contains(&"assets/custom/multi.txt"));
        assert!(paths.contains(&"assets/custom/multi.txt#child"));
    }

    #[test]
    fn create_project_script_asset_creates_file_and_registry_entry() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        create_project_script_asset(&mut state, "PlayerController").unwrap();
        let script_path = project_dir.join("assets/scripts/PlayerController.cs");

        assert!(script_path.exists());
        assert!(std::fs::read_to_string(&script_path)
            .unwrap()
            .contains("class PlayerController"));
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/scripts/PlayerController.cs"));
        assert!(state.snapshot().are_scripts_dirty);
    }

    #[test]
    fn create_project_script_asset_rejects_invalid_name() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let result = create_project_script_asset(&mut state, "bad/name");

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidScriptName(_))
        ));
    }

    #[test]
    fn create_project_script_asset_rejects_repeated_extension() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let result = create_project_script_asset(&mut state, "Player.cs.cs");

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidScriptName(_))
        ));
        assert!(!project_dir.join("assets/scripts/Player.cs").exists());
    }

    #[test]
    fn create_project_script_asset_rejects_csharp_keywords() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let result = create_project_script_asset(&mut state, "class");

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidScriptName(_))
        ));
        assert!(!project_dir.join("assets/scripts/class.cs").exists());
    }

    #[test]
    fn script_namespace_from_project_name_is_csharp_valid() {
        assert_eq!(project_script_namespace("123-project"), "Acacia123Project");
        assert_eq!(project_script_namespace("sample-project"), "SampleProject");
    }

    /// Create a project plus a single unlit material, returning the project dir,
    /// state, the material's asset id, and the absolute material source file.
    fn project_with_material() -> (tempfile::TempDir, EditorState, String, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let (relative_path, asset_id) =
            create_material_asset(&mut state, "metal", [1.0, 1.0, 1.0, 1.0]).unwrap();
        let source_file = project_dir.join(&relative_path);
        assert!(source_file.exists());
        (temp, state, asset_id.to_string(), source_file)
    }

    #[test]
    fn material_asset_exposes_editable_material_section() {
        let (_temp, state, asset_id, _file) = project_with_material();
        let asset = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.id == asset_id)
            .unwrap();
        let material_rows = asset
            .inspector_fields
            .iter()
            .filter(|field| field.group == "Material")
            .collect::<Vec<_>>();
        // One editable row per unlit descriptor field.
        assert_eq!(material_rows.len(), 5);
        assert!(material_rows.iter().all(|field| field.editable));
        // Section group is "Material", NOT "Asset" (the shell auto-promotes "Asset").
        assert!(material_rows.iter().all(|field| field.group != "Asset"));
        let base_color = material_rows
            .iter()
            .find(|field| field.field_key == "base_color")
            .unwrap();
        assert_eq!(base_color.editor_kind, "color");
        assert_eq!(base_color.value, "1, 1, 1, 1");
    }

    #[test]
    fn set_asset_field_rewrites_material_file() {
        let (_temp, mut state, asset_id, source_file) = project_with_material();
        let before = std::fs::read_to_string(&source_file).unwrap();
        assert!(before.contains("type = \"acacia.material.unlit\""));

        let op =
            set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "1, 0, 0, 1")
                .unwrap();
        assert!(op.has_effect());

        let after = std::fs::read_to_string(&source_file).unwrap();
        // The edited key is rewritten and the type header (and the rest) is kept.
        assert!(after.contains("base_color = [1.0, 0.0, 0.0, 1.0]"));
        assert!(after.contains("type = \"acacia.material.unlit\""));
        assert!(after.contains("alpha_mode = \"opaque\""));
    }

    #[test]
    fn set_asset_field_can_set_absent_key() {
        let (_temp, mut state, asset_id, source_file) = project_with_material();
        // `tiling` is absent from a freshly-created unlit material.
        assert!(!std::fs::read_to_string(&source_file)
            .unwrap()
            .contains("tiling"));

        set_project_asset_field_journaled(&mut state, &asset_id, "tiling", "2, 3").unwrap();

        let after = std::fs::read_to_string(&source_file).unwrap();
        assert!(after.contains("tiling = [2.0, 3.0]"));
    }

    #[test]
    fn set_asset_field_undo_restores_exact_prior_bytes() {
        let (_temp, mut state, asset_id, source_file) = project_with_material();
        let before = std::fs::read(&source_file).unwrap();

        let op = set_project_asset_field_journaled(
            &mut state,
            &asset_id,
            "base_color",
            "0.2, 0.4, 0.6, 1",
        )
        .unwrap();
        let after_edit = std::fs::read(&source_file).unwrap();
        assert_ne!(after_edit, before);

        op.undo().unwrap();
        assert_eq!(std::fs::read(&source_file).unwrap(), before);

        op.redo().unwrap();
        assert_eq!(std::fs::read(&source_file).unwrap(), after_edit);
    }

    #[test]
    fn set_asset_field_rejects_invalid_value() {
        let (_temp, mut state, asset_id, source_file) = project_with_material();
        let before = std::fs::read(&source_file).unwrap();

        // base_color is a color (3 or 4 numeric components); a single token is invalid.
        let err =
            set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "not-a-color")
                .unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::InvalidMaterialFieldValue { .. }
        ));
        // The file is untouched on a rejected edit.
        assert_eq!(std::fs::read(&source_file).unwrap(), before);

        // An unknown field key is rejected too.
        let err = set_project_asset_field_journaled(&mut state, &asset_id, "bogus_field", "1")
            .unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::UnknownMaterialField { .. }
        ));
    }

    #[test]
    fn set_asset_field_rejects_invalid_alpha_mode() {
        let (_temp, mut state, asset_id, _file) = project_with_material();
        let err = set_project_asset_field_journaled(&mut state, &asset_id, "alpha_mode", "ghostly")
            .unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::InvalidMaterialFieldValue { .. }
        ));
        // A valid cutoff grammar is accepted.
        set_project_asset_field_journaled(&mut state, &asset_id, "alpha_mode", "cutoff:0.5")
            .unwrap();
    }

    #[test]
    fn set_asset_field_rejects_non_material_asset() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(project_dir.join("assets/custom/player.prefab"), "prefab").unwrap();
        register_project_asset(&mut state, "assets/custom/player.prefab").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.prefab")
            .unwrap()
            .id
            .clone();

        let err =
            set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "1, 1, 1, 1")
                .unwrap_err();
        assert!(matches!(err, EditorProjectError::NotEditableMaterial(_)));
    }

    // ---- Data-asset (.acaciadata) typed inspector + editing ----

    /// A data manifest fixture covering scalar, enum, array, and asset-ref data
    /// fields. The short type name (`WeaponStatsData`) is what the file's `type`
    /// header carries. `icon` is a typed `AssetRef<TextureAsset>`.
    const DATA_MANIFEST_FIXTURE: &str = r#"{
        "schemaVersion": 1,
        "types": [
            {
                "fullName": "Game.Scripts.WeaponStatsData",
                "name": "WeaponStatsData",
                "typeId": 12237972924346918120,
                "fields": [
                    { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                    { "name": "level", "tomlKey": "level", "type": { "kind": "i32" } },
                    { "name": "power", "tomlKey": "power", "type": { "kind": "i32" } },
                    {
                        "name": "icon",
                        "tomlKey": "icon",
                        "type": {
                            "kind": "assetRef",
                            "asset_type": {
                                "id": "8c4b1d2e-1f3a-5b6c-7d8e-9f0a1b2c3d4e",
                                "key": "TextureAsset"
                            }
                        }
                    }
                ]
            },
            {
                "fullName": "Game.Scripts.DialogData",
                "name": "DialogData",
                "typeId": 14433825520200229556,
                "fields": [
                    { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                    {
                        "name": "lines",
                        "tomlKey": "lines",
                        "type": { "kind": "array", "element": { "kind": "string" } }
                    }
                ]
            }
        ]
    }"#;

    /// Write the data manifest fixture into the project's scripts-native output so
    /// `load_data_asset_manifest` finds it. Pass `None` to skip writing (simulates
    /// a never-built project).
    fn write_data_manifest(project_dir: &Path, json: Option<&str>) {
        let out_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
        std::fs::create_dir_all(&out_dir).unwrap();
        if let Some(json) = json {
            std::fs::write(out_dir.join(crate::data_fields::DATA_MANIFEST_FILE), json).unwrap();
        }
    }

    /// Create a project, write the data manifest fixture (unless `manifest` is
    /// `None`), and register a `.acaciadata` data file with the given `type` header
    /// and body. Returns the project dir, state, asset id, and the source file path.
    fn project_with_data_asset(
        manifest: Option<&str>,
        rel: &str,
        contents: &str,
    ) -> (tempfile::TempDir, EditorState, String, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        write_data_manifest(&project_dir, manifest);

        let abs = project_dir.join(rel);
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(&abs, contents).unwrap();
        register_project_asset(&mut state, rel).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == rel)
            .unwrap()
            .id
            .clone();
        (temp, state, asset_id, abs)
    }

    fn inspector_rows_for(state: &EditorState, asset_id: &str) -> Vec<InspectorField> {
        asset_entry_for(state, asset_id).inspector_fields
    }

    fn asset_entry_for(state: &EditorState, asset_id: &str) -> crate::state::AssetEntry {
        state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.id == asset_id)
            .unwrap()
    }

    #[test]
    fn data_kind_label_collapses_self_typed_registry_kind() {
        // Game data assets register under their concrete type name; the label
        // must not repeat it ("WeaponStatsData (WeaponStatsData)").
        assert_eq!(
            data_kind_label("WeaponStatsData", Some("WeaponStatsData")),
            "WeaponStatsData (Data)"
        );
        assert_eq!(
            data_kind_label("Data", Some("WeaponStatsData")),
            "WeaponStatsData (Data)"
        );
        assert_eq!(data_kind_label("Texture", None), "Texture");
    }

    #[test]
    fn data_asset_entry_surfaces_data_type_name_and_kind_label() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\npower = 7\n",
        );
        // The entry carries the data type's short name for the shell's header, and
        // the read-only Kind meta row reads "WeaponStatsData (Data)" so the asset
        // shows as its concrete ScriptableObject-style type rather than bare "Data".
        let entry = asset_entry_for(&state, &asset_id);
        assert_eq!(entry.data_type_name.as_deref(), Some("WeaponStatsData"));
        assert_eq!(entry.kind, "Data");
        let kind_row = entry
            .inspector_fields
            .iter()
            .find(|f| f.group == "Asset" && f.name == "Kind")
            .unwrap();
        assert_eq!(kind_row.value, "WeaponStatsData (Data)");
    }

    #[test]
    fn non_data_asset_entry_has_no_data_type_and_plain_kind_label() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            // A `.acacia` node file is not a data asset: no data type, plain kind.
            "assets/scenes/level.acacia",
            "[node]\nname = \"Level\"\n",
        );
        let entry = asset_entry_for(&state, &asset_id);
        assert_eq!(entry.data_type_name, None);
        let kind_row = entry
            .inspector_fields
            .iter()
            .find(|f| f.group == "Asset" && f.name == "Kind")
            .unwrap();
        assert_eq!(kind_row.value, entry.kind);
    }

    #[test]
    fn data_asset_exposes_editable_typed_section() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\npower = 7\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let data_rows = rows
            .iter()
            .filter(|field| field.group == "WeaponStatsData")
            .collect::<Vec<_>>();
        // One row per schema field (3 scalars + the `icon` asset ref), all
        // editable, grouped under the type name (NOT "Asset", which the shell
        // auto-promotes).
        assert_eq!(data_rows.len(), 4);
        assert!(data_rows.iter().all(|field| field.editable));
        assert!(data_rows.iter().all(|field| field.group != "Asset"));

        let kind = data_rows.iter().find(|f| f.field_key == "kind").unwrap();
        assert_eq!(kind.editor_kind, "text");
        assert_eq!(kind.value, "sword");
        let level = data_rows.iter().find(|f| f.field_key == "level").unwrap();
        assert_eq!(level.value, "3");
        let icon = data_rows.iter().find(|f| f.field_key == "icon").unwrap();
        assert_eq!(icon.editor_kind, "asset");
    }

    #[test]
    fn data_asset_missing_field_renders_empty_default() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/bare.acaciadata",
            // Only `kind` is set; `level`/`power` are absent from the file.
            "type = \"WeaponStatsData\"\n\nkind = \"club\"\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let power = rows.iter().find(|f| f.field_key == "power").unwrap();
        // A scalar field absent from the file renders an empty editable value.
        assert_eq!(power.value, "");
        assert!(power.editable);
    }

    #[test]
    fn data_asset_array_field_is_read_only() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/intro.acaciadata",
            "type = \"DialogData\"\n\nkind = \"intro\"\nlines = [\"hi\", \"bye\"]\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let lines = rows.iter().find(|f| f.field_key == "lines").unwrap();
        // Arrays fall back to a read-only row showing the formatted value.
        assert!(!lines.editable);
        assert_eq!(lines.editor_kind, "none");
    }

    #[test]
    fn data_asset_without_manifest_shows_build_hint() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            None,
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
        assert!(!hint.editable);
        assert!(hint.value.contains("Build Scripts"));
        // No editable typed rows when the schema was never built.
        assert!(!rows.iter().any(|f| f.group == "WeaponStatsData"));
    }

    #[test]
    fn data_asset_unknown_type_shows_unknown_hint() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/mystery.acaciadata",
            "type = \"ArmorStatsData\"\n\nkind = \"plate\"\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
        assert!(hint.value.contains("Unknown data type 'ArmorStatsData'"));
    }

    #[test]
    fn set_data_field_rewrites_file_and_journals_undo_bytes() {
        let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\npower = 7\n",
        );
        let before = std::fs::read_to_string(&source_file).unwrap();

        let op = set_project_asset_field_journaled(&mut state, &asset_id, "level", "9").unwrap();
        assert!(op.has_effect());

        let after = std::fs::read_to_string(&source_file).unwrap();
        // The edited key is rewritten; the type header and untouched keys survive.
        assert!(after.contains("level = 9"));
        assert!(after.contains("type = \"WeaponStatsData\""));
        assert!(after.contains("power = 7"));

        // Undo restores the original bytes exactly.
        op.undo().unwrap();
        assert_eq!(std::fs::read_to_string(&source_file).unwrap(), before);
        // Redo reapplies the edit.
        op.redo().unwrap();
        assert!(std::fs::read_to_string(&source_file)
            .unwrap()
            .contains("level = 9"));
    }

    #[test]
    fn set_data_field_can_set_absent_key() {
        let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nkind = \"sword\"\n",
        );
        assert!(!std::fs::read_to_string(&source_file)
            .unwrap()
            .contains("power"));

        set_project_asset_field_journaled(&mut state, &asset_id, "power", "5").unwrap();
        assert!(std::fs::read_to_string(&source_file)
            .unwrap()
            .contains("power = 5"));
    }

    #[test]
    fn set_data_field_rejects_unparseable_value() {
        let (_temp, mut state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nlevel = 1\n",
        );
        let err = set_project_asset_field_journaled(&mut state, &asset_id, "level", "not-an-int")
            .unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::InvalidDataFieldValue { .. }
        ));
    }

    #[test]
    fn set_data_field_rejects_unknown_field() {
        let (_temp, mut state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nlevel = 1\n",
        );
        let err =
            set_project_asset_field_journaled(&mut state, &asset_id, "bogus", "1").unwrap_err();
        assert!(matches!(err, EditorProjectError::UnknownDataField { .. }));
    }

    #[test]
    fn set_data_field_rejects_array_field() {
        let (_temp, mut state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/intro.acaciadata",
            "type = \"DialogData\"\n\nlines = [\"hi\"]\n",
        );
        let err =
            set_project_asset_field_journaled(&mut state, &asset_id, "lines", "a, b").unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::InvalidDataFieldValue { .. }
        ));
    }

    #[test]
    fn set_data_asset_ref_field_stores_uuid() {
        let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nkind = \"sword\"\n",
        );
        // A picked reference stores the asset's UUID string verbatim.
        set_project_asset_field_journaled(
            &mut state,
            &asset_id,
            "icon",
            "11111111-2222-3333-4444-555555555555",
        )
        .unwrap();
        assert!(std::fs::read_to_string(&source_file)
            .unwrap()
            .contains("icon = \"11111111-2222-3333-4444-555555555555\""));
    }

    #[test]
    fn clearing_data_asset_ref_field_removes_key() {
        let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nicon = \"11111111-2222-3333-4444-555555555555\"\n",
        );
        // An empty committed value unsets the reference: the key is removed from
        // the document rather than persisting as an empty string.
        set_project_asset_field_journaled(&mut state, &asset_id, "icon", "").unwrap();
        let after = std::fs::read_to_string(&source_file).unwrap();
        assert!(
            !after.contains("icon"),
            "icon key should be removed, got: {after}"
        );
    }

    #[test]
    fn data_asset_ref_inspector_row_is_asset_kind_with_asset_type() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nicon = \"11111111-2222-3333-4444-555555555555\"\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let icon = rows
            .iter()
            .find(|f| f.group == "WeaponStatsData" && f.name == "icon")
            .unwrap();
        // The AssetRef row drives the reference picker: "asset" editor kind, and
        // the descriptor key so the picker filters by asset kind.
        assert_eq!(icon.editor_kind, "asset");
        assert_eq!(icon.asset_type.as_deref(), Some("TextureAsset"));
        assert_eq!(icon.value, "11111111-2222-3333-4444-555555555555");
    }

    #[test]
    fn absent_data_asset_ref_field_displays_empty_without_error() {
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            // No `icon` key in the file: the row must still render, with an empty
            // value (an unset reference), not an error.
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nkind = \"sword\"\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let icon = rows
            .iter()
            .find(|f| f.group == "WeaponStatsData" && f.name == "icon")
            .unwrap();
        assert_eq!(icon.editor_kind, "asset");
        assert_eq!(icon.value, "");
        assert_eq!(icon.asset_type.as_deref(), Some("TextureAsset"));
    }

    #[test]
    fn data_asset_with_unbuilt_schema_is_not_editable() {
        let (_temp, mut state, asset_id, _file) = project_with_data_asset(
            None,
            "assets/data/sword.acaciadata",
            "type = \"WeaponStatsData\"\n\nlevel = 1\n",
        );
        let err =
            set_project_asset_field_journaled(&mut state, &asset_id, "level", "2").unwrap_err();
        assert!(matches!(err, EditorProjectError::NotEditableDataAsset(_)));
    }

    #[test]
    fn material_header_wins_over_data_dispatch() {
        // A `.acaciadata` whose header is a material variant is edited through the
        // material path even when a data manifest is present, and shows no data
        // rows. The data manifest here also (absurdly) lists the material type, to
        // prove the material guard fires before the manifest lookup.
        let manifest = r#"{
            "schemaVersion": 1,
            "types": [{
                "fullName": "X.acacia.material.unlit",
                "name": "acacia.material.unlit",
                "typeId": 1,
                "fields": [{ "name": "base_color", "tomlKey": "base_color", "type": { "kind": "string" } }]
            }]
        }"#;
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        write_data_manifest(&project_dir, Some(manifest));
        let (relative_path, asset_id) =
            create_material_asset(&mut state, "metal", [1.0, 1.0, 1.0, 1.0]).unwrap();
        let source_file = project_dir.join(&relative_path);
        let asset_id = asset_id.to_string();

        // Inspector: a "Material" section, no "acacia.material.unlit" data section.
        let rows = inspector_rows_for(&state, &asset_id);
        assert!(rows.iter().any(|f| f.group == "Material"));
        assert!(!rows.iter().any(|f| f.group == "acacia.material.unlit"));

        // Edit: routes through the material path (Color parsing), not data
        // (which would reject "1, 0, 0, 1" as a string-keyed write).
        set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "1, 0, 0, 1")
            .unwrap();
        assert!(std::fs::read_to_string(&source_file)
            .unwrap()
            .contains("base_color = [1.0, 0.0, 0.0, 1.0]"));
    }

    // ---- New Data Asset creation ----

    /// A manifest exercising every default-bearing field kind the creation flow can
    /// emit: scalars (string/int/float/bool), a fixed-arity vector, an enum, and an
    /// array. The short name `LootData` is what the created file's header carries.
    const CREATE_MANIFEST_FIXTURE: &str = r#"{
        "schemaVersion": 1,
        "types": [{
            "fullName": "Game.Scripts.LootData",
            "name": "LootData",
            "typeId": 99,
            "fields": [
                { "name": "label", "tomlKey": "label", "type": { "kind": "string" } },
                { "name": "value", "tomlKey": "value", "type": { "kind": "i32" } },
                { "name": "weight", "tomlKey": "weight", "type": { "kind": "f32" } },
                { "name": "unique", "tomlKey": "unique", "type": { "kind": "bool" } },
                { "name": "offset", "tomlKey": "offset", "type": { "kind": "vec3" } },
                { "name": "rarity", "tomlKey": "rarity", "type": { "kind": "enum", "variants": ["Common", "Rare", "Epic"] } },
                { "name": "tags", "tomlKey": "tags", "type": { "kind": "array", "element": { "kind": "string" } } }
            ]
        }]
    }"#;

    /// Create a project and write a data manifest fixture (or skip it for a
    /// never-built project), returning the project dir and state ready for a create.
    fn project_for_create(manifest: Option<&str>) -> (tempfile::TempDir, EditorState) {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        write_data_manifest(&project_dir, manifest);
        // Refresh so the cached type-name list (used by the snapshot) is populated.
        refresh_project_assets(&mut state).unwrap();
        (temp, state)
    }

    #[test]
    fn create_data_asset_writes_typed_defaults_and_imports() {
        let (temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
        let project_dir = temp.path().join("sample-project");

        let (relative_path, asset_id) = create_data_asset(&mut state, "LootData", "Sword").unwrap();
        assert_eq!(relative_path, "assets/data/Sword.acaciadata");

        let body = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
        // The header is the short type name; one line per field with a zero default.
        assert!(body.starts_with("type = \"LootData\"\n"));
        assert!(body.contains("label = \"\""));
        assert!(body.contains("value = 0\n"));
        assert!(body.contains("weight = 0.0\n"));
        assert!(body.contains("unique = false\n"));
        assert!(body.contains("offset = [0.0, 0.0, 0.0]\n"));
        // Enum seeds the first variant; array seeds an empty list.
        assert!(body.contains("rarity = \"Common\""));
        assert!(body.contains("tags = []\n"));

        // The defaults are valid TOML and the type header round-trips back to the
        // same schema, so the new file is inspectable as an editable data asset.
        let table: toml::Table = toml::from_str(&body).unwrap();
        assert_eq!(
            table.get("type").and_then(toml::Value::as_str),
            Some("LootData")
        );
        let rows = inspector_rows_for(&state, &asset_id.to_string());
        assert!(rows
            .iter()
            .any(|f| f.group == "LootData" && f.field_key == "value"));
    }

    #[test]
    fn create_data_asset_accepts_fully_qualified_type_name() {
        let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
        // The long name resolves to the same schema; the file header is still short.
        let (relative_path, _id) =
            create_data_asset(&mut state, "Game.Scripts.LootData", "Chest").unwrap();
        assert_eq!(relative_path, "assets/data/Chest.acaciadata");
    }

    #[test]
    fn create_data_asset_rejects_unknown_type() {
        let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
        let err = create_data_asset(&mut state, "ArmorData", "Plate").unwrap_err();
        assert!(matches!(err, EditorProjectError::UnknownDataType(_)));
    }

    #[test]
    fn create_data_asset_rejects_when_no_manifest() {
        // A never-built project has no schema, so every type is unknown.
        let (_temp, mut state) = project_for_create(None);
        let err = create_data_asset(&mut state, "LootData", "Sword").unwrap_err();
        assert!(matches!(err, EditorProjectError::UnknownDataType(_)));
    }

    #[test]
    fn create_data_asset_rejects_name_collision() {
        let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
        create_data_asset(&mut state, "LootData", "Sword").unwrap();
        // A second create at the same stem reports the existing path, matching the
        // material creation flow.
        let err = create_data_asset(&mut state, "LootData", "Sword").unwrap_err();
        assert!(matches!(err, EditorProjectError::AssetPathExists(_)));
    }

    #[test]
    fn create_data_asset_rejects_invalid_name() {
        let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
        let err = create_data_asset(&mut state, "LootData", "bad/name").unwrap_err();
        assert!(matches!(err, EditorProjectError::InvalidAssetName(_)));
    }

    #[test]
    fn refresh_populates_cached_data_asset_type_names() {
        let (_temp, state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
        assert_eq!(
            state.snapshot().data_asset_types,
            vec!["LootData".to_string()]
        );
    }

    #[test]
    fn empty_field_set_writes_header_only() {
        let manifest = r#"{
            "schemaVersion": 1,
            "types": [{ "fullName": "G.MarkerData", "name": "MarkerData", "typeId": 1, "fields": [] }]
        }"#;
        let (temp, mut state) = project_for_create(Some(manifest));
        let project_dir = temp.path().join("sample-project");
        let (relative_path, _id) = create_data_asset(&mut state, "MarkerData", "Spawn").unwrap();
        let body = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
        assert_eq!(body, "type = \"MarkerData\"\n");
    }

    // ---- Import-settings sidecar editing (sprite/texture + audio) ----

    /// Create a project plus a registered source asset at `assets/<rel>` with the
    /// given placeholder bytes, returning the project dir, state, the asset id,
    /// and the absolute source file path.
    fn project_with_source(
        rel: &str,
        bytes: &[u8],
    ) -> (tempfile::TempDir, EditorState, String, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let abs = project_dir.join("assets").join(rel);
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(&abs, bytes).unwrap();
        register_project_asset(&mut state, &format!("assets/{rel}")).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == format!("assets/{rel}"))
            .unwrap()
            .id
            .clone();
        (temp, state, asset_id, abs)
    }

    fn import_rows(state: &EditorState, asset_id: &str) -> Vec<InspectorField> {
        state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.id == asset_id)
            .unwrap()
            .inspector_fields
            .into_iter()
            .filter(|field| field.group == "Import" && field.editable)
            .collect()
    }

    #[test]
    fn sprite_asset_exposes_editable_import_section() {
        let (_temp, state, asset_id, _file) = project_with_source("sprites/hero.png", b"png");
        let rows = import_rows(&state, &asset_id);
        // One editable row per sprite import descriptor.
        assert_eq!(
            rows.len(),
            crate::import_fields::sprite_import_fields().len()
        );
        // Section is "Import", NOT "Asset" (the shell auto-promotes "Asset").
        assert!(rows.iter().all(|field| field.group == "Import"));
        // With no sidecar, every effective value is the inherited default (empty).
        assert!(rows.iter().all(|field| field.value.is_empty()));
        let filter = rows.iter().find(|f| f.field_key == "filter").unwrap();
        assert_eq!(filter.editor_kind, "enum");
        assert!(filter
            .enum_variants
            .iter()
            .any(|variant| variant == "nearest"));
        let max_size = rows.iter().find(|f| f.field_key == "max_size").unwrap();
        assert_eq!(max_size.editor_kind, "text");
    }

    #[test]
    fn audio_asset_exposes_editable_import_section() {
        let (_temp, state, asset_id, _file) = project_with_source("audio/music.wav", b"wav");
        let rows = import_rows(&state, &asset_id);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|field| field.group == "Import"));
        let load_type = rows.iter().find(|f| f.field_key == "load_type").unwrap();
        assert_eq!(load_type.editor_kind, "enum");
        assert_eq!(
            load_type.enum_variants,
            vec!["buffer".to_string(), "streaming".to_string()]
        );
    }

    #[test]
    fn import_section_shows_effective_value_from_existing_sidecar() {
        let (_temp, state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
        // Author a sidecar with one explicit override and re-snapshot.
        std::fs::write(
            source_file.with_file_name("hero.png.spriteimport"),
            "[texture]\nmax_size = 2048\ncompression = \"bc7\"\n",
        )
        .unwrap();
        let mut state = state;
        // Re-load the registry so the inspector re-reads the sidecar.
        let project_dir = source_file.ancestors().nth(3).unwrap().to_path_buf();
        state.set_assets(load_asset_registry(&project_dir).unwrap());

        let rows = import_rows(&state, &asset_id);
        let max_size = rows.iter().find(|f| f.field_key == "max_size").unwrap();
        assert_eq!(max_size.value, "2048");
        let compression = rows.iter().find(|f| f.field_key == "compression").unwrap();
        assert_eq!(compression.value, "bc7");
        // Unset fields stay inherited (empty).
        let filter = rows.iter().find(|f| f.field_key == "filter").unwrap();
        assert!(filter.value.is_empty());
    }

    #[test]
    fn edit_sprite_field_creates_sidecar_with_only_the_explicit_key() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("sprites/hero.png", b"png");
        let sidecar = source_file.with_file_name("hero.png.spriteimport");
        assert!(!sidecar.exists());

        let op =
            set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "1024").unwrap();
        assert!(op.has_effect());
        assert!(sidecar.exists());

        let written = std::fs::read_to_string(&sidecar).unwrap();
        assert!(written.contains("max_size = 1024"));
        assert!(written.contains("[texture]"));
        // Only the explicit key is pinned; nothing else is.
        assert!(!written.contains("filter"));
        assert!(!written.contains("[sprite]"));
        assert!(!written.contains("platform"));
    }

    #[test]
    fn edit_sprite_field_updates_existing_sidecar_preserving_other_keys() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("sprites/hero.png", b"png");
        let sidecar = source_file.with_file_name("hero.png.spriteimport");
        std::fs::write(
            &sidecar,
            "[texture]\ncompression = \"bc7\"\n\n[sprite]\nmode = \"grid\"\n",
        )
        .unwrap();

        set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "512").unwrap();

        let written = std::fs::read_to_string(&sidecar).unwrap();
        // The new key lands in [texture]; pre-existing keys survive.
        assert!(written.contains("max_size = 512"));
        assert!(written.contains("compression = \"bc7\""));
        assert!(written.contains("mode = \"grid\""));
    }

    #[test]
    fn edit_sprite_field_writes_into_the_sprite_table() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("sprites/hero.png", b"png");
        let sidecar = source_file.with_file_name("hero.png.spriteimport");

        set_project_asset_field_journaled(&mut state, &asset_id, "pixels_per_unit", "32").unwrap();

        let parsed: SpriteImportSettings =
            toml::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
        assert_eq!(parsed.sprite.pixels_per_unit, Some(32.0));
        assert!(parsed.texture.is_empty());
    }

    #[test]
    fn edit_audio_field_creates_root_sidecar() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("audio/music.wav", b"wav");
        let sidecar = source_file.with_file_name("music.wav.audioimport");
        assert!(!sidecar.exists());

        set_project_asset_field_journaled(&mut state, &asset_id, "load_type", "streaming").unwrap();

        let parsed: AudioImportSettings =
            toml::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
        assert_eq!(
            parsed.load_type,
            Some(acacia_import::audio_importer::AudioImportLoadType::Streaming)
        );
        assert_eq!(parsed.streaming_threshold_seconds, None);
    }

    #[test]
    fn undo_deletes_a_freshly_created_sidecar() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("sprites/hero.png", b"png");
        let sidecar = source_file.with_file_name("hero.png.spriteimport");

        let op =
            set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "1024").unwrap();
        assert!(sidecar.exists());

        op.undo().unwrap();
        // A sidecar that did not exist before is removed on undo.
        assert!(!sidecar.exists());

        op.redo().unwrap();
        assert!(sidecar.exists());
        assert!(std::fs::read_to_string(&sidecar)
            .unwrap()
            .contains("max_size = 1024"));
    }

    #[test]
    fn undo_restores_prior_sidecar_bytes() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("sprites/hero.png", b"png");
        let sidecar = source_file.with_file_name("hero.png.spriteimport");
        std::fs::write(&sidecar, "[texture]\ncompression = \"bc7\"\n").unwrap();
        let before = std::fs::read(&sidecar).unwrap();

        let op =
            set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "1024").unwrap();
        let after_edit = std::fs::read(&sidecar).unwrap();
        assert_ne!(after_edit, before);

        op.undo().unwrap();
        assert_eq!(std::fs::read(&sidecar).unwrap(), before);

        op.redo().unwrap();
        assert_eq!(std::fs::read(&sidecar).unwrap(), after_edit);
    }

    #[test]
    fn edit_import_field_rejects_invalid_value() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("sprites/hero.png", b"png");
        let sidecar = source_file.with_file_name("hero.png.spriteimport");

        // max_size is a U32; a non-numeric value is rejected.
        let err = set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "huge")
            .unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::InvalidImportFieldValue { .. }
        ));
        // An out-of-grammar enum value is rejected.
        let err = set_project_asset_field_journaled(&mut state, &asset_id, "filter", "fuzzy")
            .unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::InvalidImportFieldValue { .. }
        ));
        // An unknown field key is rejected.
        let err = set_project_asset_field_journaled(&mut state, &asset_id, "bogus_field", "1")
            .unwrap_err();
        assert!(matches!(err, EditorProjectError::UnknownImportField { .. }));
        // No sidecar was created by any rejected edit.
        assert!(!sidecar.exists());
    }

    #[test]
    fn edit_audio_field_validates_enum_grammar() {
        let (_temp, mut state, asset_id, _file) = project_with_source("audio/music.wav", b"wav");
        let err = set_project_asset_field_journaled(&mut state, &asset_id, "load_type", "lazy")
            .unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::InvalidImportFieldValue { .. }
        ));
        // A valid token is accepted.
        set_project_asset_field_journaled(&mut state, &asset_id, "load_type", "buffer").unwrap();
    }

    #[test]
    fn clearing_an_enum_field_removes_the_key() {
        let (_temp, mut state, asset_id, source_file) =
            project_with_source("sprites/hero.png", b"png");
        let sidecar = source_file.with_file_name("hero.png.spriteimport");
        std::fs::write(&sidecar, "[texture]\nfilter = \"nearest\"\n").unwrap();

        set_project_asset_field_journaled(&mut state, &asset_id, "filter", "").unwrap();

        let parsed: SpriteImportSettings =
            toml::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
        assert_eq!(parsed.texture.filter, None);
    }

    // -- Project-settings write path --------------------------------------

    use crate::settings_fields::SettingsCategory;
    use acacia_app::{
        SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsSection,
    };

    fn field(
        key: &str,
        field_type: SettingsFieldType,
        range: Option<SettingsRange>,
    ) -> SettingsFieldDef {
        SettingsFieldDef {
            key: key.to_string(),
            label: key.to_string(),
            field_type,
            tooltip: None,
            range,
            variants: None,
        }
    }

    /// A project state with `player` (int with a range, bool) and `layers`
    /// (CSV string) settings categories, rooted at a fresh temp dir. No
    /// `ProjectSettings/` files exist yet.
    fn state_with_settings() -> (tempfile::TempDir, EditorState) {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
        let player = SettingsCategory::new(
            "player",
            "Player",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Window".to_string(),
                    fields: vec![
                        field(
                            "default_width",
                            SettingsFieldType::Int,
                            Some(SettingsRange {
                                min: 320.0,
                                max: 7680.0,
                            }),
                        ),
                        field("vsync", SettingsFieldType::Bool, None),
                    ],
                }],
            },
        );
        let layers = SettingsCategory::new(
            "layers",
            "Layers",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Layers".to_string(),
                    fields: vec![field("layer_names", SettingsFieldType::String, None)],
                }],
            },
        );
        state.set_settings_categories(vec![player, layers]);
        (temp, state)
    }

    fn settings_path(dir: &Path, key: &str) -> PathBuf {
        dir.join("ProjectSettings")
            .join(format!("{key}.acaciadata"))
    }

    #[test]
    fn set_project_setting_creates_file_and_writes_value() {
        let (temp, mut state) = state_with_settings();
        let path = settings_path(temp.path(), "player");
        assert!(!path.exists());

        let op = set_project_setting_journaled(&mut state, "player/default_width", "2560").unwrap();
        assert!(op.has_effect());

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("default_width = 2560"));
        // The history recorded the matching label.
        assert_eq!(
            state.next_undo_label(),
            Some("Edit setting player/default_width")
        );
    }

    #[test]
    fn set_project_setting_preserves_unrelated_keys() {
        let (temp, mut state) = state_with_settings();
        let path = settings_path(temp.path(), "player");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "default_width = 1280\nvsync = true\n").unwrap();

        set_project_setting_journaled(&mut state, "player/default_width", "1920").unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("default_width = 1920"));
        // The untouched key survives.
        assert!(text.contains("vsync = true"));
    }

    #[test]
    fn set_project_setting_clamps_into_range() {
        let (temp, mut state) = state_with_settings();
        let path = settings_path(temp.path(), "player");

        // Above-max clamps down to 7680.
        set_project_setting_journaled(&mut state, "player/default_width", "99999").unwrap();
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("default_width = 7680"));

        // Below-min clamps up to 320.
        set_project_setting_journaled(&mut state, "player/default_width", "10").unwrap();
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("default_width = 320"));
    }

    #[test]
    fn set_project_setting_layer_names_indexed_write() {
        let (temp, mut state) = state_with_settings();
        let path = settings_path(temp.path(), "layers");

        // Writing slot 0 then slot 3 produces a 32-token CSV with both set.
        set_project_setting_journaled(&mut state, "layers/layer_names[0]", "Default").unwrap();
        set_project_setting_journaled(&mut state, "layers/layer_names[3]", "UI").unwrap();

        let document = std::fs::read_to_string(&path)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        let csv = document
            .get("layer_names")
            .and_then(toml::Value::as_str)
            .unwrap();
        let slots: Vec<&str> = csv.split(',').collect();
        assert_eq!(slots.len(), 32);
        assert_eq!(slots[0], "Default");
        assert_eq!(slots[3], "UI");
        assert_eq!(slots[1], "");
    }

    #[test]
    fn set_project_setting_undo_restores_prior_bytes() {
        let (temp, mut state) = state_with_settings();
        let path = settings_path(temp.path(), "player");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "default_width = 1280\n").unwrap();
        let before = std::fs::read(&path).unwrap();

        let op = set_project_setting_journaled(&mut state, "player/default_width", "1920").unwrap();
        let after_edit = std::fs::read(&path).unwrap();
        assert_ne!(after_edit, before);

        op.undo().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);

        op.redo().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), after_edit);
    }

    #[test]
    fn set_project_setting_undo_deletes_created_file() {
        let (temp, mut state) = state_with_settings();
        let path = settings_path(temp.path(), "player");
        assert!(!path.exists());

        let op = set_project_setting_journaled(&mut state, "player/default_width", "2560").unwrap();
        assert!(op.created);
        assert!(path.exists());

        // Undoing the very first edit (which created the file) removes it again.
        op.undo().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn set_project_setting_rejects_unknown_category_and_field() {
        let (_temp, mut state) = state_with_settings();

        assert!(matches!(
            set_project_setting_journaled(&mut state, "ghost/foo", "1"),
            Err(EditorProjectError::UnknownSettingsCategory(_))
        ));
        assert!(matches!(
            set_project_setting_journaled(&mut state, "player/missing", "1"),
            Err(EditorProjectError::UnknownSettingsField { .. })
        ));
        assert!(matches!(
            set_project_setting_journaled(&mut state, "noslash", "1"),
            Err(EditorProjectError::InvalidSettingFieldKey(_))
        ));
    }

    #[test]
    fn set_project_setting_rejects_invalid_numeric_value() {
        let (_temp, mut state) = state_with_settings();
        assert!(matches!(
            set_project_setting_journaled(&mut state, "player/default_width", "not-a-number"),
            Err(EditorProjectError::InvalidSettingsFieldValue { .. })
        ));
    }

    #[test]
    fn cancel_handle_starts_uncancelled_and_trips_on_cancel() {
        let handle = BuildCancelHandle::new();
        assert!(!handle.is_cancelled());
        handle.cancel();
        assert!(handle.is_cancelled());
        // Idempotent: a second cancel keeps it tripped and does not panic.
        handle.cancel();
        assert!(handle.is_cancelled());
    }

    #[test]
    fn cancel_handle_clone_shares_state() {
        let handle = BuildCancelHandle::new();
        let clone = handle.clone();
        handle.cancel();
        // The clone observes the same atomic flag (Arc-shared), so the UI-side
        // clone tripping cancellation is seen by the worker-side handle.
        assert!(clone.is_cancelled());
    }

    #[test]
    fn run_build_scripts_aborts_before_work_when_already_cancelled() {
        // A handle tripped before the build starts must short-circuit with the
        // distinct BuildCancelled outcome, never reaching ProjectManifest::load
        // (so a bogus project dir is fine — we should never touch it).
        let handle = BuildCancelHandle::new();
        handle.cancel();
        let params = BuildScriptsParams {
            project_dir: PathBuf::from("/this/path/does/not/exist"),
        };
        let result = run_build_scripts_blocking(&params, &handle);
        assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
    }

    #[test]
    fn run_cancellable_command_captures_output_when_not_cancelled() {
        // Stand-in for dotnet: `echo hi` writes to stdout and exits 0. The
        // cancellable runner must capture that output and report success, proving
        // the spawn + drain + try_wait path matches Command::output() semantics.
        let handle = BuildCancelHandle::new();
        let mut command = Command::new("echo");
        command.arg("hi");
        let output = run_cancellable_command(command, &handle, |err| {
            EditorProjectError::DotnetUnavailable(err.to_string())
        })
        .expect("echo should run");
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hi");
    }

    #[test]
    fn run_cancellable_command_kills_live_child_on_cancel() {
        // Stand-in for a long `dotnet build`: `sleep 30` would block for 30s if
        // not killed. Trip the handle from another thread shortly after spawn;
        // the runner must kill the child and return BuildCancelled well before
        // the sleep would have elapsed. This exercises the live-child kill seam.
        let handle = BuildCancelHandle::new();
        let canceller = handle.clone();
        let killer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            canceller.cancel();
        });

        let mut command = Command::new("sleep");
        command.arg("30");
        let start = std::time::Instant::now();
        let result = run_cancellable_command(command, &handle, |err| {
            EditorProjectError::DotnetUnavailable(err.to_string())
        });
        let elapsed = start.elapsed();
        killer.join().unwrap();

        assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
        // The kill must land far sooner than the 30s sleep; allow generous slack
        // for CI scheduling while still proving we did not wait out the sleep.
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "cancel did not kill the child promptly: {elapsed:?}"
        );
    }
}
