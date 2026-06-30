use std::collections::HashMap;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_api_desc::FieldDescriptor;
use acacia_asset::{
    registry::{AssetRegistry, RegistryEntry},
    AssetKey, ImportManifest, PlatformProfile,
};
use acacia_core::AssetId;
#[cfg(feature = "editor-package-acacia-audio")]
use acacia_import::audio_importer::AudioImportSettings;
use acacia_import::sprite_settings::SpriteImportSettings;
use acacia_import::{compute_input_fingerprint, ImportOptions, ImportOutcome, ImporterRegistry};
use acacia_node::{read_node_file, to_toml_string, write_node_file, NodeFile};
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
    parse_component_field_value, AnimationKeyView, AnimationLaneView, AnimationPanelView,
    AssetEntry, AssetLifecycleState, ConsoleLevel, EditorState, InspectorField, Node,
    NodeDimension, ScriptBehaviorEntry, ScriptDimension, TimelineClipView, TimelinePanelView,
    TimelineTrackView,
};
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::state::{TimelineSampleEdit, TimelineSampleValue};
#[cfg(feature = "editor-package-acacia-timeline")]
use acacia_animation::{AnimationCurve, InterpolationMode, Keyframe};
#[cfg(feature = "editor-package-acacia-timeline")]
use glam::{Quat, Vec3};

const EDITOR_SCRIPT_OUTPUT_DIR: &str = "build/editor/debug/scripts-native";
const BEHAVIOR_MANIFEST_FILE: &str = "behavior_manifest.json";
/// Sibling of `behavior_manifest.json` in the scripts-native output, written by
/// `FieldScanner` from the generator's baked `GeneratedDescriptorManifest`. Holds
/// the full typed `FieldDescriptor` set per script (keyed by `script://`), which
/// the inspector renders and attach seeds from. `behavior_manifest.json` itself
/// carries no fields, so this is the script-field source of truth.
const DESCRIPTOR_MANIFEST_FILE: &str = "descriptor_manifest.json";
/// The descriptor key prefix the source generator stamps on every script
/// descriptor (`script://GameAssembly/<FullyQualifiedName>`). Used to recover a
/// script's full name from its descriptor so fields attach to the matching
/// behaviour entry.
const SCRIPT_DESCRIPTOR_KEY_PREFIX: &str = "script://GameAssembly/";

struct EditorDotnetTools {
    engine_paths: scaffold::EnginePaths,
    field_scanner_dll: Option<PathBuf>,
    source: EditorDotnetToolSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EditorDotnetToolSource {
    ExplicitEngineDir,
    AppBundle,
    Workspace,
}

impl EditorDotnetTools {
    fn can_rebuild_workspace_projects(&self) -> bool {
        self.source == EditorDotnetToolSource::Workspace
    }
}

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

/// Tolerant view of `descriptor_manifest.json` for harvesting script fields. Only
/// each descriptor's `key` (to recognise `script://` entries and recover the full
/// name) and raw `fields` are read; the raw fields are decoded one at a time into
/// [`FieldDescriptor`] so an unknown field type skips that field rather than the
/// whole manifest. A missing `components`/`fields` array decodes as empty.
#[derive(Debug, Deserialize)]
struct DescriptorManifestFile {
    #[serde(default)]
    components: Vec<DescriptorManifestComponent>,
}

#[derive(Debug, Deserialize)]
struct DescriptorManifestComponent {
    key: String,
    #[serde(default)]
    fields: Vec<serde_json::Value>,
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
    /// The script's node dimension, derived by the source generator from the C#
    /// base class and written as `"general"`/`"2d"`/`"3d"`.
    dimension: String,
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
    NoStartupWorld,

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

    #[error("engine package '{0}' is not enabled")]
    EnginePackageDisabled(&'static str),

    #[error("invalid asset name '{0}'")]
    InvalidAssetName(String),

    #[error("asset '{0}' is not an editable material")]
    NotEditableMaterial(String),

    #[error("asset '{0}' is not an editable data asset; run Build Scripts to harvest its schema")]
    NotEditableDataAsset(String),

    #[error("asset '{0}' is not an editable animation clip")]
    NotEditableAnimationClip(String),

    #[error("unknown data type '{0}'; run Build Scripts to harvest its schema")]
    UnknownDataType(String),

    #[error("unknown data field '{field}' for data type '{data_type}'")]
    UnknownDataField { data_type: String, field: String },

    #[error("invalid value for data field '{field}': {message}")]
    InvalidDataFieldValue { field: String, message: String },

    #[error("asset '{0}' has no editable fields")]
    NotEditableAsset(String),

    #[error("asset '{0}' is not an editable UI document")]
    NotEditableUiDocument(String),

    #[error("asset '{0}' is not an editable CSS stylesheet")]
    NotEditableCssStylesheet(String),

    #[error(
        "stylesheet href '{href}' in UI document asset '{asset}' is not a project-local .css file"
    )]
    InvalidUiStylesheetHref { asset: String, href: String },

    #[error("stylesheet href '{href}' for UI document asset '{asset}' was not found")]
    UiStylesheetNotFound { asset: String, href: String },

    #[error("asset '{0}' is not an editable node asset")]
    NotEditableNodeAsset(String),

    #[error("unknown node asset field '{field}'")]
    UnknownNodeAssetField { field: String },

    #[error("invalid value for node asset field '{field}': {message}")]
    InvalidNodeAssetFieldValue { field: String, message: String },

    #[error(transparent)]
    UiDocument(#[from] crate::ui_document::UiDocumentError),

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

    #[error("unknown timeline field '{0}'")]
    UnknownTimelineField(String),

    #[error("invalid value for timeline field '{field}': {message}")]
    InvalidTimelineFieldValue { field: String, message: String },

    #[error("timeline track '{track}' not found in asset '{asset}'")]
    TimelineTrackNotFound { asset: String, track: String },

    #[error("timeline clip '{clip}' not found on track '{track}' in asset '{asset}'")]
    TimelineClipNotFound {
        asset: String,
        track: String,
        clip: String,
    },

    #[error("invalid timeline edit: {0}")]
    InvalidTimelineEdit(String),

    #[error("invalid animation clip edit: {0}")]
    InvalidAnimationClipEdit(String),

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

    #[error("Acacia.SourceGenerator build failed: {0}")]
    SourceGeneratorBuildFailed(String),

    #[error("Acacia.Engine editor build failed: {0}")]
    EngineBuildFailed(String),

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
    let loaded_world = load_startup_world(&project_dir, &manifest)?;
    let assets = load_asset_registry(&project_dir)?;
    let script_behaviors = load_script_behavior_manifest(&project_dir);
    let viewport_status = loaded_world
        .as_ref()
        .map(|world| format!("Loaded startup world: {}", world.node_file.header.name))
        .unwrap_or_else(|| "Project has no startup world.".to_string());

    state.set_project(
        manifest.project.name,
        project_dir.display().to_string(),
        viewport_status,
    );
    if let Some(world) = loaded_world {
        state.set_world_document(world.relative_path, &world.node_file.header);
        state.set_nodes(nodes_from_file(world.node_file));
    } else {
        state.set_nodes(Vec::new());
    }
    let project_has_scripts = assets.iter().any(|asset| asset.kind == "Script");
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    match script_behaviors {
        Ok((behaviors, descriptor_status)) => {
            let has_behaviors = !behaviors.is_empty();
            state.set_script_behavior_manifest(behaviors, None);
            // The behaviour manifest loaded, but its sibling descriptor manifest
            // (the script-field source of truth) may be missing or broken, which
            // leaves scripts field-less in the inspector. Tell the user once, with
            // the path and the remedy, rather than letting it be silent.
            report_descriptor_manifest_status(state, &descriptor_status, has_behaviors);
        }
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
) -> Result<(Vec<ScriptBehaviorEntry>, DescriptorManifestStatus), EditorProjectError> {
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
    // Accept only the current schema. New manifest shapes must update the editor
    // and generator together instead of relying on hidden forward compatibility.
    if parsed.schema_version != 1 {
        return Err(EditorProjectError::BehaviorManifestInvalid(format!(
            "{}: unsupported schema version {}",
            manifest_path.display(),
            parsed.schema_version
        )));
    }

    // The serialized field descriptors live in the sibling `descriptor_manifest.json`
    // (each script is a `scripting`-category component descriptor keyed by full
    // name), not in `behavior_manifest.json`. Load them best-effort and attach by
    // full name so the inspector can render typed, editable script-field rows. A
    // missing or malformed descriptor manifest leaves every script field-less,
    // which degrades to the header-only inspector — never a load failure.
    let (mut script_fields, descriptor_status) = load_script_field_descriptors(project_dir);

    let mut behaviors = Vec::with_capacity(parsed.behaviors.len());
    for entry in parsed.behaviors {
        let Some(dimension) = ScriptDimension::from_wire_key(&entry.dimension) else {
            return Err(EditorProjectError::BehaviorManifestInvalid(format!(
                "{}: behavior {} has unsupported dimension {:?}; expected general, 2d, or 3d",
                manifest_path.display(),
                entry.full_name,
                entry.dimension
            )));
        };
        behaviors.push(ScriptBehaviorEntry {
            fields: script_fields.remove(&entry.full_name).unwrap_or_default(),
            full_name: entry.full_name,
            simple_name: entry.name,
            type_id: entry.type_id,
            callback_mask: entry.callback_mask,
            dimension,
        });
    }
    behaviors.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then_with(|| a.type_id.cmp(&b.type_id))
    });
    behaviors.dedup_by(|a, b| a.full_name == b.full_name);
    Ok((behaviors, descriptor_status))
}

/// How the sibling `descriptor_manifest.json` load went. Tracked alongside the
/// harvested fields so the caller can emit one clear console message: every
/// non-`Loaded` state leaves scripts field-less in the inspector, and the user
/// deserves to know *why* (rather than silently seeing header-only scripts, the
/// dogfooding silent path). Rendering stays forward-compatible regardless — the
/// status drives only the console, never the field map.
#[derive(Clone, Debug, Eq, PartialEq)]
enum DescriptorManifestStatus {
    /// The manifest was read and parsed. Scripts carry their fields.
    Loaded,
    /// No `descriptor_manifest.json` next to the behaviour manifest. Normal for a
    /// never-built project or an older `FieldScanner`; only worth a console note
    /// when behaviours nonetheless exist (so the build is stale/partial).
    Absent,
    /// The file exists but could not be read (IO error) or parsed (malformed JSON).
    /// A real fault: the build wrote a broken manifest. Carries the path for the
    /// console message.
    Broken(PathBuf),
}

/// Load every script's serialized field descriptors from `descriptor_manifest.json`,
/// keyed by the script's fully qualified name. The manifest lists one descriptor
/// per script (recognised by the `script://GameAssembly/` key prefix the generator
/// stamps); each descriptor's `fields` carry the same `FieldDescriptor` shape used
/// for engine components, so the inspector can render and seed them directly.
///
/// This is best-effort and tolerant by design: a missing or malformed manifest
/// yields an empty map (the inspector then shows the script header alone), and a
/// single field whose `ty` the editor cannot decode (e.g. a future field-type kind)
/// is skipped rather than failing its whole script. That keeps the editor
/// forward-compatible with a newer generator without a schema bump here. The
/// returned [`DescriptorManifestStatus`] lets the caller report *why* fields are
/// missing without changing this forward-compatible rendering.
fn load_script_field_descriptors(
    project_dir: &Path,
) -> (
    HashMap<String, Vec<FieldDescriptor>>,
    DescriptorManifestStatus,
) {
    let manifest_path = project_dir
        .join(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(DESCRIPTOR_MANIFEST_FILE);
    if !manifest_path.exists() {
        return (HashMap::new(), DescriptorManifestStatus::Absent);
    }
    let Ok(text) = std::fs::read_to_string(&manifest_path) else {
        return (
            HashMap::new(),
            DescriptorManifestStatus::Broken(manifest_path),
        );
    };
    let fields = parse_script_field_descriptors(&text);
    // The body parsed but yielded nothing decodable (truncated, wrong shape, or
    // non-script content). Treat as broken so the user is told rather than seeing
    // silent field-less scripts; an empty-but-valid manifest with zero scripts is
    // indistinguishable here and harmless to flag.
    if fields.is_empty() && serde_json::from_str::<DescriptorManifestFile>(&text).is_err() {
        return (fields, DescriptorManifestStatus::Broken(manifest_path));
    }
    (fields, DescriptorManifestStatus::Loaded)
}

/// Parse the script field descriptors out of a `descriptor_manifest.json` body.
/// Split from [`load_script_field_descriptors`] so it can be exercised without a
/// filesystem fixture. Tolerant: a manifest that does not parse, a non-script
/// descriptor, or an individual field with an undecodable type are all skipped.
fn parse_script_field_descriptors(text: &str) -> HashMap<String, Vec<FieldDescriptor>> {
    let Ok(manifest) = serde_json::from_str::<DescriptorManifestFile>(text) else {
        return HashMap::new();
    };
    let mut by_full_name = HashMap::new();
    for descriptor in manifest.components {
        let Some(full_name) = descriptor.key.strip_prefix(SCRIPT_DESCRIPTOR_KEY_PREFIX) else {
            // Engine component descriptors share this file's shape but are not
            // scripts; only `script://`-keyed entries map to script behaviours.
            continue;
        };
        // Decode each field independently so one undecodable type does not drop
        // the rest of the script's fields.
        let fields = descriptor
            .fields
            .into_iter()
            .filter_map(|field| serde_json::from_value::<FieldDescriptor>(field).ok())
            .collect();
        by_full_name.insert(full_name.to_string(), fields);
    }
    by_full_name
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

/// Emit one console message describing why scripts may show no inspector fields,
/// based on how the descriptor manifest load went. Called once per behaviour
/// manifest load (project open and Build Scripts), so it is not spammy.
///
/// - `Loaded`: nothing to report.
/// - `Absent` with no behaviours: silent (a never-built project has nothing yet).
/// - `Absent` with behaviours: a stale/partial build wrote behaviours but no field
///   descriptors, so the inspector shows header-only scripts -> `Warn` + remedy.
/// - `Broken`: the manifest exists but is unreadable/unparseable -> `Error` naming
///   the path and the remedy. The rendering still degrades gracefully (no fields).
fn report_descriptor_manifest_status(
    state: &mut EditorState,
    status: &DescriptorManifestStatus,
    has_behaviors: bool,
) {
    if let Some((level, message)) = descriptor_status_console(status, has_behaviors) {
        match level {
            ConsoleLevel::Warn => state.report_warn(message, "scripting"),
            ConsoleLevel::Error => state.report_error(message, "scripting"),
            ConsoleLevel::Info => state.report_info(message, "scripting"),
        }
    }
}

/// Map a descriptor-manifest status to the console line (and severity) the user
/// should see, or `None` when nothing is worth reporting. Shared by the
/// project-open path (which reports directly) and the Build Scripts path (which
/// carries the message in [`BuildOutcome::descriptor_warning`] for the UI thread).
fn descriptor_status_console(
    status: &DescriptorManifestStatus,
    has_behaviors: bool,
) -> Option<(ConsoleLevel, String)> {
    match status {
        DescriptorManifestStatus::Loaded => None,
        DescriptorManifestStatus::Absent => has_behaviors.then(|| {
            (
                ConsoleLevel::Warn,
                "script field descriptors (descriptor_manifest.json) were not found; scripts \
                 will show no editable fields in the inspector. Run Build Scripts to regenerate \
                 them."
                    .to_string(),
            )
        }),
        DescriptorManifestStatus::Broken(path) => Some((
            ConsoleLevel::Error,
            format!(
                "script field descriptors at {} could not be read; scripts will show no editable \
                 fields in the inspector. Run Build Scripts to regenerate them.",
                path.display()
            ),
        )),
    }
}

pub fn save_project_world_from_state(state: &EditorState) -> Result<(), EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }

    let Some(world_path) = state.world_document_path() else {
        return Err(EditorProjectError::NoStartupWorld);
    };

    let (_, world_file) =
        writable_project_relative_file(Path::new(state.project_path()), world_path)?;
    let node_file = state.to_node_file()?;
    write_node_file(&world_file, &node_file)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectAssetRefreshMode {
    ScanOnly,
    ImportStale,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectAssetRefreshOptions {
    pub mode: ProjectAssetRefreshMode,
}

impl ProjectAssetRefreshOptions {
    pub fn scan_only() -> Self {
        Self {
            mode: ProjectAssetRefreshMode::ScanOnly,
        }
    }

    pub fn import_stale() -> Self {
        Self {
            mode: ProjectAssetRefreshMode::ImportStale,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectAssetRefreshOutcome {
    pub asset_count: usize,
    pub stale_count: usize,
    pub imported_count: usize,
}

pub fn refresh_project_assets(
    state: &mut EditorState,
) -> Result<ProjectAssetRefreshOutcome, EditorProjectError> {
    refresh_project_assets_with_options(state, ProjectAssetRefreshOptions::scan_only())
}

pub fn refresh_project_assets_with_options(
    state: &mut EditorState,
    options: ProjectAssetRefreshOptions,
) -> Result<ProjectAssetRefreshOutcome, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Full)?;
    let stale_source_paths = stale_source_paths_from_assets(&assets);
    let stale_count = stale_source_paths.len();
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);

    let imported_count = match options.mode {
        ProjectAssetRefreshMode::ScanOnly => 0,
        ProjectAssetRefreshMode::ImportStale => {
            import_project_asset_sources(state, stale_source_paths)?.len()
        }
    };
    let asset_count = state.snapshot().assets.len();

    match options.mode {
        ProjectAssetRefreshMode::ScanOnly => {
            state.report_info("Asset registry refreshed.", "assets");
        }
        ProjectAssetRefreshMode::ImportStale if imported_count == 0 => {
            state.report_info(
                "Asset registry refreshed; no stale assets to reimport.",
                "assets",
            );
        }
        ProjectAssetRefreshMode::ImportStale => {
            state.report_info(
                format!("Asset registry refreshed and reimported {imported_count} stale assets."),
                "assets",
            );
        }
    }

    Ok(ProjectAssetRefreshOutcome {
        asset_count,
        stale_count,
        imported_count,
    })
}

/// Refresh asset rows after a successful script build without running a full
/// stale-import scan. Script builds only need newly reconciled source assets plus
/// the harvested data-asset schema; checking imported dependencies here makes
/// large Tiled projects block the editor even though no import was requested.
pub fn refresh_project_assets_after_script_build(
    state: &mut EditorState,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Fast)?;
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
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

    // A `.acaciadata` carries a `type` header that selects its editor: a timeline
    // routes to the timeline field path, a harvested data type to the data path.
    // Materials, non-`.acaciadata` files, and data files with no known schema fall
    // through to the material path, which produces the appropriate not-editable error.
    if extension == "acaciadata" {
        if let Some(type_header) = read_data_type_header(&source_file) {
            if is_timeline_type(&type_header) {
                return set_project_timeline_field_journaled(
                    state,
                    project_dir,
                    registry,
                    id,
                    asset_id,
                    source_file,
                    field_key,
                    value,
                );
            }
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

fn set_project_timeline_field_journaled(
    state: &mut EditorState,
    project_dir: PathBuf,
    registry: AssetRegistry,
    id: AssetId,
    asset_id: &str,
    source_file: PathBuf,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    if field_key != "duration" {
        return Err(EditorProjectError::UnknownTimelineField(
            field_key.to_string(),
        ));
    }

    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: format!("existing timeline is not valid TOML: {err}"),
        }
    })?;
    let duration = value.trim().parse::<f64>().map_err(|err| {
        EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: err.to_string(),
        }
    })?;
    if !duration.is_finite() || duration < 0.0 {
        return Err(EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: "duration must be a finite non-negative number".to_string(),
        });
    }

    // `duration` is a top-level key of the `.acaciadata` timeline envelope (beside
    // the `type` header), not nested under a `[timeline]` table. `toml_edit`
    // preserves the `type` header, comments, ordering, and untouched keys.
    document["duration"] = toml_edit::value(duration);

    let after_bytes = document.to_string().into_bytes();
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label: format!("Edit timeline {asset_id}.{field_key}"),
            project_dir,
            before_registry_toml: registry.to_toml()?,
            after_registry_toml: registry.to_toml()?,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let registry_toml = registry.to_toml()?;
    state.replace_assets_undoable(
        format!("Edit timeline {asset_id}.{field_key}"),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited timeline {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        label: format!("Edit timeline {asset_id}.{field_key}"),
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

/// Generate a stable, unique id for a freshly authored timeline track, clip, or
/// marker. The short uuid suffix keeps the id readable in the source document
/// while guaranteeing it never collides with an existing entry.
fn timeline_generate_id(prefix: &str) -> String {
    let uuid = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}-{}", &uuid[..8])
}

/// Validate a timeline time value (a clip start or marker time): finite and
/// non-negative. Returns the value as the `f64` the document stores.
fn timeline_time_value(value: f64, field: &str) -> Result<f64, EditorProjectError> {
    if !value.is_finite() || value < 0.0 {
        return Err(EditorProjectError::InvalidTimelineEdit(format!(
            "{field} must be a finite, non-negative number"
        )));
    }
    Ok(value)
}

/// Validate a clip duration: finite and strictly positive (a zero-length clip
/// occupies no time on its lane).
fn timeline_duration_value(value: f64) -> Result<f64, EditorProjectError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(EditorProjectError::InvalidTimelineEdit(
            "clip duration must be a finite, positive number".to_string(),
        ));
    }
    Ok(value)
}

/// Borrow `key` on `table` as a `toml_edit` array-of-tables, creating it (or
/// upgrading an empty inline `key = []` array, which is how a freshly created
/// timeline writes its collections) so a `[[key]]` entry can be appended. A
/// non-empty value that is not already an array-of-tables is rejected rather
/// than silently reshaped.
///
/// A created/upgraded collection is re-inserted at the END of `table`: TOML
/// requires `[[key]]` sections to follow every scalar/inline key at their level,
/// so leaving the key in place would let the inline keys written after it (e.g.
/// `groups = []`) be captured into the array's tables on the next parse.
fn timeline_array_of_tables<'a>(
    table: &'a mut toml_edit::Table,
    key: &str,
) -> Result<&'a mut toml_edit::ArrayOfTables, EditorProjectError> {
    let needs_create = match table.get(key) {
        None => true,
        Some(item) => item.as_array().is_some_and(toml_edit::Array::is_empty),
    };
    if needs_create {
        table.remove(key);
        table.insert(
            key,
            toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()),
        );
    }
    table
        .get_mut(key)
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| {
            EditorProjectError::InvalidTimelineEdit(format!("'{key}' is not an array of tables"))
        })
}

/// Position of the `[[tracks]]` entry whose `id` matches `track_id`.
fn timeline_find_track(tracks: &toml_edit::ArrayOfTables, track_id: &str) -> Option<usize> {
    tracks
        .iter()
        .position(|track| track.get("id").and_then(toml_edit::Item::as_str) == Some(track_id))
}

/// Locate the clip table `clip_id` on track `track_id` and hand it to `edit` for
/// in-place mutation. Missing track or clip is a typed error; nothing is written
/// unless `edit` mutates the document.
fn timeline_with_clip(
    document: &mut toml_edit::DocumentMut,
    asset: &str,
    track_id: &str,
    clip_id: &str,
    edit: impl FnOnce(&mut toml_edit::Table),
) -> Result<(), EditorProjectError> {
    let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
    let track_index = timeline_find_track(tracks, track_id).ok_or_else(|| {
        EditorProjectError::TimelineTrackNotFound {
            asset: asset.to_string(),
            track: track_id.to_string(),
        }
    })?;
    let track = tracks.get_mut(track_index).expect("track index in range");
    let clips = timeline_array_of_tables(track, "clips")?;
    let clip_index = clips
        .iter()
        .position(|clip| clip.get("id").and_then(toml_edit::Item::as_str) == Some(clip_id))
        .ok_or_else(|| EditorProjectError::TimelineClipNotFound {
            asset: asset.to_string(),
            track: track_id.to_string(),
            clip: clip_id.to_string(),
        })?;
    edit(clips.get_mut(clip_index).expect("clip index in range"));
    Ok(())
}

/// Shared engine for the timeline structural-edit commands. Opens the selected
/// asset, verifies it is a `type = "Timeline"` `.acaciadata`, parses it with
/// `toml_edit` (preserving comments, ordering, the `type` header, and untouched
/// keys), runs `mutate` to rewrite the document, then writes it atomically and
/// journals the rewrite for undo/redo exactly like the duration edit. A `mutate`
/// that leaves the bytes unchanged yields a no-effect operation.
fn edit_timeline_document_journaled(
    state: &mut EditorState,
    asset_id: &str,
    label: String,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;
    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let is_timeline = read_data_type_header(&source_file)
        .map(|header| is_timeline_type(&header))
        .unwrap_or(false);
    if extension != "acaciadata" || !is_timeline {
        return Err(EditorProjectError::NotEditableDataAsset(
            asset_id.to_string(),
        ));
    }

    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidTimelineEdit(format!(
            "existing timeline is not valid TOML: {err}"
        ))
    })?;

    mutate(&mut document)?;

    let after_bytes = document.to_string().into_bytes();
    let registry_toml = registry.to_toml()?;
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("{label}."), "timeline");

    Ok(AssetFilesystemOperation {
        label,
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

fn animation_positive_value(value: &str, field: &str) -> Result<f64, EditorProjectError> {
    let parsed = value.trim().parse::<f64>().map_err(|err| {
        EditorProjectError::InvalidAnimationClipEdit(format!(
            "{field} must be a finite, positive number: {err}"
        ))
    })?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return Err(EditorProjectError::InvalidAnimationClipEdit(format!(
            "{field} must be a finite, positive number"
        )));
    }
    Ok(parsed)
}

fn animation_clip2d_frames_mut(
    document: &mut toml_edit::DocumentMut,
) -> Result<&mut toml_edit::ArrayOfTables, EditorProjectError> {
    document
        .as_table_mut()
        .get_mut("frames")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| {
            EditorProjectError::InvalidAnimationClipEdit(
                "AnimationClip2D.frames must be an array of frame tables".to_string(),
            )
        })
}

fn edit_animation_clip_document_journaled(
    state: &mut EditorState,
    asset_id: &str,
    expected_type: &str,
    label: String,
    validate_reimport: bool,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableAnimationClip(asset_id.to_string()))?;
    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let has_expected_type = read_data_type_header(&source_file)
        .map(|header| header == expected_type)
        .unwrap_or(false);
    if extension != "acaciadata" || !has_expected_type {
        return Err(EditorProjectError::NotEditableAnimationClip(
            asset_id.to_string(),
        ));
    }

    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableAnimationClip(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidAnimationClipEdit(format!(
            "existing {expected_type} is not valid TOML: {err}"
        ))
    })?;

    mutate(&mut document)?;

    let after_bytes = document.to_string().into_bytes();
    let registry_toml = registry.to_toml()?;
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    if validate_reimport {
        if let Err(err) =
            import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true))
        {
            write_project_file_atomically(&source_file, &before_bytes)?;
            let _ =
                import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
            return Err(err);
        }
    } else {
        let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
    }
    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("{label}."), "animation");

    Ok(AssetFilesystemOperation {
        label,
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

pub(crate) fn animation_clip2d_set_sample_rate(
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    let frame_duration = 1.0 / sample_rate;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_2D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.sample_rate"),
        false,
        move |document| {
            document["frame_duration"] = toml_edit::value(frame_duration);
            Ok(())
        },
    )
}

pub(crate) fn animation_clip3d_set_sample_rate(
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_3D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.sample_rate"),
        true,
        move |document| {
            document["sample_rate"] = toml_edit::value(sample_rate);
            Ok(())
        },
    )
}

pub(crate) fn animation_clip2d_set_key_duration(
    state: &mut EditorState,
    asset_id: &str,
    key_index: usize,
    duration: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let duration = animation_positive_value(duration, "key duration")?;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_2D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.frames[{key_index}].duration"),
        false,
        move |document| {
            let frames = animation_clip2d_frames_mut(document)?;
            let frame = frames.get_mut(key_index).ok_or_else(|| {
                EditorProjectError::InvalidAnimationClipEdit(format!(
                    "frame index {key_index} is outside the AnimationClip2D frame range"
                ))
            })?;
            frame["duration"] = toml_edit::value(duration);
            Ok(())
        },
    )
}

/// How far a default-authored `TransformPosition` clip lifts its node along +Y
/// over the clip duration. A track/clip added through the editor's `+ Track` /
/// `+ Clip` buttons is otherwise value-less; a visible default ramp makes the
/// new clip immediately previewable when the playhead scrubs across it (M4).
const TIMELINE_DEFAULT_POSITION_RISE: f32 = 2.0;
/// Uniform scale a default-authored `TransformScale` clip grows to over its
/// duration (from the node's authored scale).
const TIMELINE_DEFAULT_SCALE_FACTOR: f32 = 1.5;
/// A quarter turn about +Y (x, y, z, w), the end pose of a default-authored
/// `TransformRotation` clip. `sin(45deg) = cos(45deg) = 1/sqrt(2)`.
const TIMELINE_DEFAULT_ROTATION_END: [f32; 4] = [
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
];

/// Resolve the scene node a freshly added track should drive. Prefers the
/// currently selected 3D node (Unity's "bind the track to the selected object"
/// model), falling back to the first 3D node in the scene. Returns `None` for a
/// scene with no 3D node, in which case the caller writes a placeholder slot id.
fn timeline_default_binding_target(state: &EditorState) -> Option<String> {
    let snapshot = state.snapshot();
    if !snapshot.selected_node_id.is_empty() {
        if let Some(node) = snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
        {
            if node.dimension == NodeDimension::D3 {
                return Some(node.name.clone());
            }
        }
    }
    snapshot
        .nodes
        .iter()
        .find(|node| node.dimension == NodeDimension::D3)
        .map(|node| node.name.clone())
}

/// Authored 3D transforms keyed by node name, so a default clip ramp can start
/// from the bound node's rest pose (the node animates from where it sits rather
/// than snapping to the origin). The first node wins on a duplicate name, the
/// same unique-name assumption the play-mode transform overlay relies on.
fn timeline_scene_transforms(
    state: &EditorState,
) -> HashMap<String, ([f32; 3], [f32; 4], [f32; 3])> {
    let mut transforms = HashMap::new();
    for node in &state.snapshot().nodes {
        if node.dimension == NodeDimension::D3 {
            transforms.entry(node.name.clone()).or_insert((
                node.position,
                node.rotation,
                node.scale,
            ));
        }
    }
    transforms
}

/// Ensure a `[[bindings]]` slot named `slot_id` exists, creating it as an
/// `Entity` binding if absent. Tracks reference a binding slot by id; the editor
/// encodes the target scene node's name *as* the slot id (an allowed key) so the
/// strict C# `TimelineTomlLoader` — which rejects any unknown binding key —
/// still loads the file, and the preview sampler resolves the slot id straight
/// to a scene node by name. Multiple tracks on one node share a single slot.
fn timeline_ensure_binding_slot(
    document: &mut toml_edit::DocumentMut,
    slot_id: &str,
) -> Result<(), EditorProjectError> {
    let bindings = timeline_array_of_tables(document.as_table_mut(), "bindings")?;
    let exists = bindings
        .iter()
        .any(|slot| slot.get("id").and_then(toml_edit::Item::as_str) == Some(slot_id));
    if !exists {
        let mut slot = toml_edit::Table::new();
        slot["id"] = toml_edit::value(slot_id);
        slot["kind"] = toml_edit::value("Entity");
        slot["required"] = toml_edit::value(true);
        bindings.push(slot);
    }
    Ok(())
}

/// Build one `{ time = .., value = [..] }` inline keyframe table. `value` is a
/// 3- or 4-element vector (the C# loader reads `[x,y,z]` for position/scale and
/// `[x,y,z,w]` for rotation).
fn timeline_keyframe_inline(time: f64, value: &[f32]) -> toml_edit::Value {
    let mut keyframe = toml_edit::InlineTable::new();
    keyframe.insert("time", time.into());
    let mut components = toml_edit::Array::new();
    for &component in value {
        components.push(f64::from(component));
    }
    keyframe.insert("value", toml_edit::Value::Array(components));
    toml_edit::Value::InlineTable(keyframe)
}

/// A two-keyframe ramp `[{time=t0,value=v0}, {time=t1,value=v1}]` as an inline
/// array, the curve payload a `TransformPosition`/`Scale`/`Rotation` clip needs.
fn timeline_ramp_keyframes(t0: f64, v0: &[f32], t1: f64, v1: &[f32]) -> toml_edit::Item {
    let mut keyframes = toml_edit::Array::new();
    keyframes.push(timeline_keyframe_inline(t0, v0));
    keyframes.push(timeline_keyframe_inline(t1, v1));
    toml_edit::Item::Value(toml_edit::Value::Array(keyframes))
}

/// Write a default `interpolation` + two-keyframe `keyframes` ramp onto a freshly
/// added transform clip so it has sampleable values from the moment it is
/// created. The ramp starts at the bound node's authored pose (`base`) and moves
/// it a visible amount over `duration` seconds.
///
/// Returns `true` when a valid payload was written. Only the three transform track
/// types are editor-authorable; any other type yields `false` (no payload), and
/// the caller must reject the clip rather than emit a `{id, start, duration}` table
/// the strict runtime loader would refuse (it requires per-type keys such as
/// `keyframes`/`sound`). Authoring those payloads is out of M4's scope.
fn timeline_apply_default_keyframes(
    clip: &mut toml_edit::Table,
    track_type: &str,
    binding: Option<&str>,
    transforms: &HashMap<String, ([f32; 3], [f32; 4], [f32; 3])>,
    duration: f64,
) -> bool {
    let base = binding.and_then(|node| transforms.get(node));
    match track_type {
        "TransformPosition" => {
            let start = base.map_or([0.0, 0.0, 0.0], |(position, _, _)| *position);
            let end = [
                start[0],
                start[1] + TIMELINE_DEFAULT_POSITION_RISE,
                start[2],
            ];
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_ramp_keyframes(0.0, &start, duration, &end);
            true
        }
        "TransformScale" => {
            let start = base.map_or([1.0, 1.0, 1.0], |(_, _, scale)| *scale);
            let end = [
                start[0] * TIMELINE_DEFAULT_SCALE_FACTOR,
                start[1] * TIMELINE_DEFAULT_SCALE_FACTOR,
                start[2] * TIMELINE_DEFAULT_SCALE_FACTOR,
            ];
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_ramp_keyframes(0.0, &start, duration, &end);
            true
        }
        "TransformRotation" => {
            let start = base.map_or([0.0, 0.0, 0.0, 1.0], |(_, rotation, _)| *rotation);
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] =
                timeline_ramp_keyframes(0.0, &start, duration, &TIMELINE_DEFAULT_ROTATION_END);
            true
        }
        _ => false,
    }
}

/// Append a new `[[tracks]]` lane to a timeline. Returns the rewrite operation
/// and the generated track id so the caller can focus the new lane.
pub fn timeline_add_track(
    state: &mut EditorState,
    asset_id: &str,
    name: &str,
    type_name: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let track_id = timeline_generate_id("track");
    let inserted = track_id.clone();
    let name = name.to_string();
    let type_name = type_name.to_string();
    // The binding slot id is the target scene node's name; fall back to the
    // track name when the scene has no 3D node to drive (still a valid slot id,
    // just not previewable until a matching node exists).
    let slot_id = timeline_default_binding_target(state).unwrap_or_else(|| name.clone());
    let op = edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Add timeline track {track_id}"),
        move |document| {
            timeline_ensure_binding_slot(document, &slot_id)?;
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let mut track = toml_edit::Table::new();
            track["id"] = toml_edit::value(inserted);
            track["name"] = toml_edit::value(name);
            track["type"] = toml_edit::value(type_name);
            track["binding"] = toml_edit::value(slot_id);
            track["muted"] = toml_edit::value(false);
            track["locked"] = toml_edit::value(false);
            tracks.push(track);
            Ok(())
        },
    )?;
    Ok((op, track_id))
}

/// Remove a track (and all of its clips) from a timeline.
pub fn timeline_remove_track(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Remove timeline track {track_id}"),
        move |document| {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let index = timeline_find_track(tracks, &track_key).ok_or(
                EditorProjectError::TimelineTrackNotFound {
                    asset,
                    track: track_key,
                },
            )?;
            tracks.remove(index);
            Ok(())
        },
    )
}

/// Append a clip to a track lane. Returns the rewrite operation and the
/// generated clip id.
pub fn timeline_add_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    start: f64,
    duration: f64,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let start = timeline_time_value(start, "clip start")?;
    let duration = timeline_duration_value(duration)?;
    let clip_id = timeline_generate_id("clip");
    let inserted = clip_id.clone();
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    // Resolved up front (the journaled mutate closure has no `state`) so a
    // default transform-clip ramp can start from the bound node's rest pose.
    let transforms = timeline_scene_transforms(state);
    let op = edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Add timeline clip {clip_id}"),
        move |document| {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let index = timeline_find_track(tracks, &track_key).ok_or_else(|| {
                EditorProjectError::TimelineTrackNotFound {
                    asset: asset.clone(),
                    track: track_key.clone(),
                }
            })?;
            let track = tracks.get_mut(index).expect("track index in range");
            let track_type = track
                .get("type")
                .and_then(toml_edit::Item::as_str)
                .unwrap_or_default()
                .to_string();
            let binding = track
                .get("binding")
                .and_then(toml_edit::Item::as_str)
                .map(str::to_string);
            let clips = timeline_array_of_tables(track, "clips")?;
            let mut clip = toml_edit::Table::new();
            clip["id"] = toml_edit::value(inserted);
            clip["start"] = toml_edit::value(start);
            clip["duration"] = toml_edit::value(duration);
            if !timeline_apply_default_keyframes(
                &mut clip,
                &track_type,
                binding.as_deref(),
                &transforms,
                duration,
            ) {
                // Refuse to write a payload-less clip the strict runtime loader
                // would reject. The mutated document is discarded on `Err`
                // (`edit_timeline_document_journaled` only writes on `Ok`), so the
                // asset is untouched. Non-transform clip authoring is out of M4's
                // scope.
                return Err(EditorProjectError::InvalidTimelineEdit(format!(
                    "cannot author a clip on track type '{track_type}': \
                     only TransformPosition, TransformScale, and TransformRotation \
                     clips are editor-authorable"
                )));
            }
            clips.push(clip);
            Ok(())
        },
    )?;
    Ok((op, clip_id))
}

/// Remove a single clip from a track.
pub fn timeline_remove_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Remove timeline clip {clip_id}"),
        move |document| {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let index = timeline_find_track(tracks, &track_key).ok_or_else(|| {
                EditorProjectError::TimelineTrackNotFound {
                    asset: asset.clone(),
                    track: track_key.clone(),
                }
            })?;
            let track = tracks.get_mut(index).expect("track index in range");
            let clips = timeline_array_of_tables(track, "clips")?;
            let clip_index = clips
                .iter()
                .position(|clip| {
                    clip.get("id").and_then(toml_edit::Item::as_str) == Some(clip_key.as_str())
                })
                .ok_or(EditorProjectError::TimelineClipNotFound {
                    asset,
                    track: track_key,
                    clip: clip_key,
                })?;
            clips.remove(clip_index);
            Ok(())
        },
    )
}

/// Move a clip along its lane: set a new `start`, leaving its `duration` intact.
pub fn timeline_move_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    new_start: f64,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let new_start = timeline_time_value(new_start, "clip start")?;
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Move timeline clip {clip_id}"),
        move |document| {
            timeline_with_clip(document, &asset, &track_key, &clip_key, |clip| {
                clip["start"] = toml_edit::value(new_start);
            })
        },
    )
}

/// Trim a clip: set both a new `start` and `duration` (an edge drag in the
/// clip-lane canvas).
pub fn timeline_trim_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    new_start: f64,
    new_duration: f64,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let new_start = timeline_time_value(new_start, "clip start")?;
    let new_duration = timeline_duration_value(new_duration)?;
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Trim timeline clip {clip_id}"),
        move |document| {
            timeline_with_clip(document, &asset, &track_key, &clip_key, |clip| {
                clip["start"] = toml_edit::value(new_start);
                clip["duration"] = toml_edit::value(new_duration);
            })
        },
    )
}

/// Append a `[[markers]]` entry to a timeline. Returns the rewrite operation and
/// the generated marker id.
pub fn timeline_add_marker(
    state: &mut EditorState,
    asset_id: &str,
    name: &str,
    time: f64,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let time = timeline_time_value(time, "marker time")?;
    let marker_id = timeline_generate_id("marker");
    let inserted = marker_id.clone();
    let name = name.to_string();
    let op = edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Add timeline marker {marker_id}"),
        move |document| {
            let markers = timeline_array_of_tables(document.as_table_mut(), "markers")?;
            let mut marker = toml_edit::Table::new();
            marker["id"] = toml_edit::value(inserted);
            marker["name"] = toml_edit::value(name);
            marker["time"] = toml_edit::value(time);
            markers.push(marker);
            Ok(())
        },
    )?;
    Ok((op, marker_id))
}

/// Remove a marker from a timeline.
pub fn timeline_remove_marker(
    state: &mut EditorState,
    asset_id: &str,
    marker_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let marker_key = marker_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Remove timeline marker {marker_id}"),
        move |document| {
            let markers = timeline_array_of_tables(document.as_table_mut(), "markers")?;
            let index = markers
                .iter()
                .position(|marker| {
                    marker.get("id").and_then(toml_edit::Item::as_str) == Some(marker_key.as_str())
                })
                .ok_or_else(|| {
                    EditorProjectError::InvalidTimelineEdit(format!(
                        "marker '{marker_key}' not found"
                    ))
                })?;
            markers.remove(index);
            Ok(())
        },
    )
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
        #[cfg(feature = "editor-package-acacia-audio")]
        ImportKind::Audio => toml::from_str::<AudioImportSettings>(text)
            .map(|_| ())
            .map_err(|err| err.to_string()),
        #[cfg(not(feature = "editor-package-acacia-audio"))]
        ImportKind::Audio => {
            Err("audio import settings are not enabled in this editor build".to_string())
        }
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
/// Create an empty animation-clip asset at `assets/animations/<name>.acaciadata`
/// and reconcile it into the registry. Returns the project-relative path. The
/// clip starts with no skeleton and no tracks; the Animation window inspects it
/// as an animation-clip context rather than a timeline asset.
pub fn create_animation_clip_asset(
    state: &mut EditorState,
    name: &str,
    duration: f32,
    sample_rate: f32,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/animations/{stem}.acaciadata");
    let clip_path = project_dir.join(&relative_path);
    if clip_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            clip_path.display().to_string(),
        ));
    }
    if let Some(parent) = clip_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let source = format!(
        "type = \"AnimationClip3D\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = {}\n\
         sample_rate = {}\n\
         loop_mode = \"Once\"\n",
        duration.max(0.0),
        sample_rate.max(1.0)
    );
    std::fs::write(&clip_path, source)?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(format!("Created animation clip {stem}."), "assets");
    Ok(relative_path)
}

/// The `type` header value that marks an `.acaciadata` file as a timeline.
///
/// A timeline is a typed data asset (`.acaciadata`) whose `type` header is
/// `Timeline`, mirroring how a material `.acaciadata` carries its shader id. The
/// importer copies this header into the registry `type_name`, so a built timeline
/// reports kind `Timeline` with no extra inference. The editor owns this type
/// end-to-end (the C# runtime loads it via `TimelineTomlText`); it is never a
/// `DataAssetGenerator`-harvested type, so the generic data inspector yields to
/// the bespoke timeline path for it.
const TIMELINE_DATA_TYPE: &str = "Timeline";
const ANIMATION_CLIP_2D_DATA_TYPE: &str = "AnimationClip2D";
const ANIMATION_CLIP_3D_DATA_TYPE: &str = "AnimationClip3D";

/// Whether an `.acaciadata` `type` header names the engine timeline type.
fn is_timeline_type(type_header: &str) -> bool {
    type_header == TIMELINE_DATA_TYPE
}

fn is_animation_clip_data_type(type_header: &str) -> bool {
    matches!(
        type_header,
        ANIMATION_CLIP_2D_DATA_TYPE | ANIMATION_CLIP_3D_DATA_TYPE
    )
}

/// The timeline document schema id the C# `TimelineTomlLoader` requires
/// (`schema = "acacia.timeline.v1"`); mirrors `TimelineAsset.V1Schema`. Written
/// on creation so an editor-authored timeline loads through the strict runtime
/// loader without a separate migration step.
const TIMELINE_SCHEMA_V1: &str = "acacia.timeline.v1";

/// Create an empty timeline asset at `assets/timelines/<name>.acaciadata`.
///
/// The document is a typed data asset: a `type = "Timeline"` header followed by
/// the timeline document fields (`schema` + `duration` plus explicit empty
/// `bindings` / `tracks` / `markers` / `groups` arrays) at the top level, the
/// shape consumed by `TimelineTomlText.LoadAsset`. The `schema` key is required
/// by the runtime loader; the empty arrays give the timeline editor stable
/// top-level collections to populate.
pub fn create_timeline_asset(
    state: &mut EditorState,
    name: &str,
    duration: f32,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/timelines/{stem}.acaciadata");
    let timeline_path = project_dir.join(&relative_path);
    if timeline_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            timeline_path.display().to_string(),
        ));
    }
    if let Some(parent) = timeline_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let duration = duration.max(0.0);
    let content = format!(
        "type = \"{TIMELINE_DATA_TYPE}\"\n\
         schema = \"{TIMELINE_SCHEMA_V1}\"\n\
         duration = {duration}\n\
         bindings = []\n\
         tracks = []\n\
         markers = []\n\
         groups = []\n",
    );
    std::fs::write(&timeline_path, content)?;
    // Import through the copy pipeline (not a bare registry reconcile) so the
    // `type = "Timeline"` header is stamped onto the registry `type_name`; that is
    // what gives a built timeline kind `Timeline` rather than the generic `Data`.
    if let Err(err) = import_project_asset(state, &relative_path, false) {
        let _ = std::fs::remove_file(&timeline_path);
        return Err(err);
    }
    state.report_info(format!("Created timeline {stem}."), "assets");
    Ok(relative_path)
}

/// Default markup for a freshly created UI document. Valid HTML-style markup that
/// `acacia_ui::parse_ui_document` parses into a panel with a label and a button.
/// Every element carries the editor's stable `data-acacia-id` so the Inspector
/// can expose an authoring hierarchy without deriving ids from order or tags.
const DEFAULT_UI_DOCUMENT: &str = "<html>\n  <head>\n    <style>\n      #panel-root { padding: 12px; }\n      #title { font-size: 18px; }\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\" id=\"title\">New Document</label>\n      <button data-acacia-id=\"button\" id=\"button\">Click</button>\n    </panel>\n  </body>\n</html>\n";

/// Create a UI document asset at `assets/ui/<name>.html` from the default
/// template and reconcile it into the registry. Returns the project-relative
/// path. The runtime loads UI markup via the UIDocument loader; the editor only
/// needs the file plus a registry record.
pub fn create_ui_document_asset(
    state: &mut EditorState,
    name: &str,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/ui/{stem}.html");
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

/// Edit one field of a stable UI document element and journal the file rewrite
/// for undo/redo. The element is identified only by `data-acacia-id`; missing ids
/// or duplicate ids are hard errors rather than compatibility fallbacks.
pub fn edit_ui_document_element_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let after_markup =
        crate::ui_document::edit_ui_element_field(&markup, element_id, field, value)?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Edit UI document {asset_id}.{element_id}.{field}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited UI element {element_id}.{field}."), "ui");

    Ok(AssetFilesystemOperation {
        label,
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

/// Edit one selector or declaration value in a stylesheet linked from a
/// UIDocument and journal the stylesheet rewrite for undo/redo. The stylesheet
/// remains a separate file; this does not inline it into the HTML.
pub fn edit_ui_document_stylesheet_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    href: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let stylesheet_file =
        resolve_ui_stylesheet_source_file(&project_dir, &source_file, asset_id, href)?;

    let before_bytes = std::fs::read(&stylesheet_file)?;
    let css = String::from_utf8(before_bytes.clone()).map_err(|_| {
        EditorProjectError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        }
    })?;
    let after_css = crate::ui_document::edit_stylesheet_field(&css, field, value)?;
    let after_bytes = after_css.into_bytes();
    let label = format!("Edit UI stylesheet {asset_id}:{href}.{field}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&stylesheet_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited UI stylesheet {href}.{field}."), "ui");

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: stylesheet_file,
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Edit one selector or declaration value in a standalone CSS asset and journal
/// the stylesheet rewrite for undo/redo.
pub fn edit_css_stylesheet_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_css_stylesheet_path(&source_path) {
        return Err(EditorProjectError::NotEditableCssStylesheet(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableCssStylesheet(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let css = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableCssStylesheet(asset_id.to_string()))?;
    let after_css = crate::ui_document::edit_stylesheet_field(&css, field, value)?;
    let after_bytes = after_css.into_bytes();
    let label = format!("Edit CSS stylesheet {asset_id}.{field}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(
        format!("Edited CSS stylesheet {asset_id}.{field}."),
        "assets",
    );

    Ok(AssetFilesystemOperation {
        label,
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

struct UiStyleSourceBuffer {
    kind: crate::ui_document::UiStyleSourceKind,
    key: String,
    css: String,
    linked_file: Option<PathBuf>,
    embedded_range: Option<Range<usize>>,
}

/// Set an Inspector-authored CSS style field for a stable UIDocument element and
/// journal every touched source file for undo/redo. The operation resolves the
/// selected element's active CSS declaration first. Existing linked declarations
/// stay in their linked `.css` file, embedded `<style>` declarations stay in the
/// HTML source, and missing declarations create an explicit `#id` rule in the
/// last editable stylesheet source.
pub fn set_ui_document_style_property_journaled(
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    property: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_markup_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_markup_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let root = crate::ui_document::parse_ui_document(&markup)?;
    let sources = ui_style_source_buffers(&project_dir, &source_file, asset_id, &markup)?;
    let source_refs = sources
        .iter()
        .map(|source| crate::ui_document::UiStylesheetSource {
            kind: source.kind,
            key: source.key.as_str(),
            css: source.css.as_str(),
        })
        .collect::<Vec<_>>();
    let resolved =
        crate::ui_document::resolve_element_style_properties(&root, element_id, &source_refs)?;
    let selector = crate::ui_document::css_selector_for_element(&root, element_id)?;
    let property = property.trim();

    let mut after_markup: Option<String> = None;
    let mut css_rewrite: Option<(PathBuf, Vec<u8>, Vec<u8>)> = None;
    let mut edited_source_label = "style".to_string();

    if let Some(active) = resolved.iter().find(|entry| entry.property == property) {
        match active.source_kind {
            crate::ui_document::UiStyleSourceKind::Inline => {
                let next = crate::ui_document::set_inline_style_property(
                    &markup, element_id, property, value,
                )?;
                after_markup = Some(next);
                edited_source_label = "inline style".to_string();
            }
            crate::ui_document::UiStyleSourceKind::EmbeddedStyle => {
                let source = sources
                    .iter()
                    .find(|source| source.key == active.source_key)
                    .ok_or_else(|| {
                        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(
                            active.source_key.clone(),
                        )
                    })?;
                let field = stylesheet_declaration_field(active)?;
                let after_css =
                    crate::ui_document::edit_stylesheet_field(&source.css, &field, value)?;
                after_markup = Some(replace_embedded_style_block(&markup, source, &after_css)?);
                edited_source_label = active.source_key.clone();
            }
            crate::ui_document::UiStyleSourceKind::LinkedStylesheet => {
                let source = sources
                    .iter()
                    .find(|source| source.key == active.source_key)
                    .ok_or_else(|| {
                        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(
                            active.source_key.clone(),
                        )
                    })?;
                let field = stylesheet_declaration_field(active)?;
                let after_css =
                    crate::ui_document::edit_stylesheet_field(&source.css, &field, value)?;
                let linked_file = source.linked_file.clone().ok_or_else(|| {
                    EditorProjectError::InvalidUiStylesheetHref {
                        asset: asset_id.to_string(),
                        href: active.source_key.clone(),
                    }
                })?;
                css_rewrite = Some((
                    linked_file,
                    source.css.as_bytes().to_vec(),
                    after_css.into_bytes(),
                ));
                edited_source_label = active.source_key.clone();
            }
        }
    } else if let Some(source) = sources.iter().rev().find(|source| {
        matches!(
            source.kind,
            crate::ui_document::UiStyleSourceKind::EmbeddedStyle
                | crate::ui_document::UiStyleSourceKind::LinkedStylesheet
        )
    }) {
        let after_css =
            crate::ui_document::set_stylesheet_property(&source.css, &selector, property, value)?;
        match source.kind {
            crate::ui_document::UiStyleSourceKind::EmbeddedStyle => {
                after_markup = Some(replace_embedded_style_block(&markup, source, &after_css)?);
                edited_source_label = source.key.clone();
            }
            crate::ui_document::UiStyleSourceKind::LinkedStylesheet => {
                let linked_file = source.linked_file.clone().ok_or_else(|| {
                    EditorProjectError::InvalidUiStylesheetHref {
                        asset: asset_id.to_string(),
                        href: source.key.clone(),
                    }
                })?;
                css_rewrite = Some((
                    linked_file,
                    source.css.as_bytes().to_vec(),
                    after_css.into_bytes(),
                ));
                edited_source_label = source.key.clone();
            }
            crate::ui_document::UiStyleSourceKind::Inline => {}
        }
    } else {
        let rule = format!("{selector} {{\n  {property}: {};\n}}\n", value.trim());
        after_markup = Some(insert_embedded_style_block(&markup, &rule)?);
        edited_source_label = "style:0".to_string();
    }

    let registry_toml = registry.to_toml()?;
    let label = format!("Set UI style {asset_id}.{element_id}.{property}");
    let mut rewrites = Vec::new();

    if let Some(next_markup) = after_markup {
        let after_bytes = next_markup.into_bytes();
        if after_bytes != before_markup_bytes {
            write_project_file_atomically(&source_file, &after_bytes)?;
            rewrites.push(AssetFileRewrite {
                file: source_file.clone(),
                reimport_file: source_file.clone(),
                asset_id: id,
                created: false,
                before_bytes: before_markup_bytes,
                after_bytes,
            });
        }
    }

    if let Some((file, before_bytes, after_bytes)) = css_rewrite {
        if after_bytes != before_bytes {
            write_project_file_atomically(&file, &after_bytes)?;
            rewrites.push(AssetFileRewrite {
                file,
                reimport_file: source_file.clone(),
                asset_id: id,
                created: false,
                before_bytes,
                after_bytes,
            });
        }
    }

    if !rewrites.is_empty() {
        let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
        state.replace_assets_undoable(
            label.clone(),
            asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
        );
        state.report_info(
            format!("Set UI style {element_id}.{property} in {edited_source_label}."),
            "ui",
        );
    }

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites,
    })
}

/// Insert one authored UI element template into a UIDocument source file and
/// journal the rewrite for undo/redo. `parent_element_id == ""` inserts under
/// the document body; otherwise the parent is resolved by required
/// `data-acacia-id`.
pub fn insert_ui_document_element_template_journaled(
    state: &mut EditorState,
    asset_id: &str,
    parent_element_id: &str,
    template_key: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let (after_markup, inserted_id) =
        crate::ui_document::insert_ui_element_template(&markup, parent_element_id, template_key)?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Insert UI document {asset_id}.{inserted_id}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok((
            AssetFilesystemOperation {
                label,
                project_dir,
                before_registry_toml: registry_toml.clone(),
                after_registry_toml: registry_toml,
                moves: Vec::new(),
                rewrites: Vec::new(),
            },
            inserted_id,
        ));
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Inserted UI element {inserted_id}."), "ui");

    Ok((
        AssetFilesystemOperation {
            label,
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
        },
        inserted_id,
    ))
}

/// Add explicit `data-acacia-id` attributes to authored elements in a UIDocument
/// source file and journal the rewrite for undo/redo. This is an intentional
/// source migration step for imported HTML; the parser and editor paths remain
/// strict after the ids have been written.
pub fn prepare_ui_document_authoring_ids_journaled(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(AssetFilesystemOperation, usize), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let (after_markup, inserted_count) = crate::ui_document::add_missing_authoring_ids(&markup)?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Prepare UI document {asset_id} authoring ids");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok((
            AssetFilesystemOperation {
                label,
                project_dir,
                before_registry_toml: registry_toml.clone(),
                after_registry_toml: registry_toml,
                moves: Vec::new(),
                rewrites: Vec::new(),
            },
            inserted_count,
        ));
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Added {inserted_count} UI authoring ids."), "ui");

    Ok((
        AssetFilesystemOperation {
            label,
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
        },
        inserted_count,
    ))
}

/// Edit one authoring field on a local node inside a Node asset source file.
/// The selected node comes from the Asset Structure panel; edits rewrite the
/// `.acacia` source in place and are journaled for undo/redo.
pub fn edit_node_asset_node_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    node_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if entry.type_name.as_deref() != Some("Node") || !is_node_asset_path(&source_path) {
        return Err(EditorProjectError::NotEditableNodeAsset(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableNodeAsset(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let content = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableNodeAsset(asset_id.to_string()))?;
    let mut node_file: NodeFile = toml::from_str(&content).map_err(acacia_node::NodeError::from)?;
    let format_version = node_file.header.format_version;
    let Some(index) = node_file
        .nodes
        .iter()
        .position(|node| node.id.to_string() == node_id)
    else {
        return Err(EditorProjectError::NotEditableNodeAsset(
            node_id.to_string(),
        ));
    };

    let mut node = Node::from_node_data(node_file.nodes[index].clone(), format_version);
    match field {
        "name" => {
            let name = value.trim();
            if name.is_empty() || name.chars().any(char::is_control) {
                return Err(EditorProjectError::InvalidNodeAssetFieldValue {
                    field: field.to_string(),
                    message: "name must be non-empty text".to_string(),
                });
            }
            node.name = name.to_string();
        }
        "active" => {
            node.active = parse_bool_field(value).ok_or_else(|| {
                EditorProjectError::InvalidNodeAssetFieldValue {
                    field: field.to_string(),
                    message: "expected true or false".to_string(),
                }
            })?;
        }
        "order" => {
            node.order = value.trim().parse::<i32>().map_err(|err| {
                EditorProjectError::InvalidNodeAssetFieldValue {
                    field: field.to_string(),
                    message: err.to_string(),
                }
            })?;
        }
        other => {
            return Err(EditorProjectError::UnknownNodeAssetField {
                field: other.to_string(),
            });
        }
    }
    node_file.nodes[index] = node.to_node_data()?;

    let after_bytes = to_toml_string(&node_file)?.into_bytes();
    let label = format!("Edit node asset {asset_id}.{node_id}.{field}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(
        format!("Edited Node asset node {node_id}.{field}."),
        "assets",
    );

    Ok(AssetFilesystemOperation {
        label,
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
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    registry.register_with_type(&relative_path, "Node");
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Created node asset {stem}."), "assets");
    Ok(relative_path)
}

pub fn write_existing_node_asset(
    state: &mut EditorState,
    relative_path: &str,
    node_asset: &NodeFile,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stripped = relative_path
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(relative_path)
        .trim_start_matches('/');
    let (normalized, node_asset_path) = writable_project_relative_file(&project_dir, stripped)?;
    write_node_file(&node_asset_path, node_asset)?;
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    registry.register_with_type(&normalized, "Node");
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Updated node asset {normalized}."), "assets");
    Ok(normalized)
}

pub fn create_primitive_mesh_asset(
    state: &mut EditorState,
    shape: &str,
    name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    #[cfg(not(feature = "editor-package-acacia-render3d"))]
    {
        let _ = (state, shape, name);
        return Err(EditorProjectError::EnginePackageDisabled("acacia-render3d"));
    }

    #[cfg(feature = "editor-package-acacia-render3d")]
    {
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
}

/// Create an unlit material asset at `assets/materials/<name>.acaciadata` with
/// the given base color and import it so it loads at runtime. Returns the new
/// asset's project-relative path and id.
pub fn create_material_asset(
    state: &mut EditorState,
    name: &str,
    base_color: [f32; 4],
) -> Result<(String, AssetId), EditorProjectError> {
    #[cfg(not(feature = "editor-package-acacia-render"))]
    {
        let _ = (state, name, base_color);
        return Err(EditorProjectError::EnginePackageDisabled("acacia-render"));
    }

    #[cfg(feature = "editor-package-acacia-render")]
    {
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
#[derive(Clone, Debug, PartialEq)]
pub struct BuildOutcome {
    /// Directory the compiled scripts and behavior manifest were written to.
    pub output_dir: PathBuf,
    /// The compiled script behaviors discovered from the freshly built manifest.
    pub behaviors: Vec<ScriptBehaviorEntry>,
    /// The informational console line the build reports on success.
    pub info_message: String,
    /// A console warning to surface alongside the success line when the build
    /// produced behaviours but no usable script-field descriptors (the descriptor
    /// manifest is missing or broken), so the inspector will show header-only
    /// scripts. `None` when descriptors loaded cleanly or there is nothing to flag.
    pub descriptor_warning: Option<String>,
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
                // Kill the whole process group first so the CLI's grandchildren
                // (dotnet/gradle/xcodebuild) die too, not just `acacia`. The
                // child was spawned as its own group leader (pgid == pid), so the
                // negative-pid signal targets exactly that group, never the
                // editor's own. (A grandchild that fully daemonizes -- e.g. the
                // adb server -- escapes, which is inherent to Unix.)
                kill_process_group(child.id());
                // Then the direct child, for std's reaping bookkeeping and as the
                // fallback on platforms without process-group kill. Best effort:
                // an already-exited child errors harmlessly.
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
        // Close the spawn->park TOCTOU: a cancel() that landed in the window
        // between spawn and this call saw an empty slot and skipped the kill,
        // leaving a live child nothing would ever stop. cancel() and park() both
        // serialize on this mutex, so honoring an already-requested cancel here
        // is race-free -- either we kill now, or cancel() runs after us and finds
        // the child in the slot.
        if self.requested.load(Ordering::SeqCst) {
            if let Some(child) = guard.as_mut() {
                kill_process_group(child.id());
                let _ = child.kill();
            }
        }
        Ok(())
    }

    /// Remove the parked child from the slot (after it has exited), so a later
    /// cancel does not try to kill a reaped process.
    fn unpark(&self) -> Option<Child> {
        self.child.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Put a build child in its own process group (Unix) before spawn, so [`cancel`]
/// can signal the whole tree -- the CLI's grandchildren, not just `acacia` --
/// with one negative-pid kill. `process_group(0)` makes the child a group leader
/// (pgid == pid). No-op on non-Unix.
///
/// [`cancel`]: BuildCancelHandle::cancel
fn isolate_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = command;
    }
}

/// Best-effort `SIGKILL` of the process group led by `pid` (Unix). The child is
/// spawned via [`isolate_process_group`], so its pgid equals its pid and `-pid`
/// targets that group. Harmless if the group is already gone (`ESRCH`). No-op on
/// non-Unix.
fn kill_process_group(pid: u32) {
    #[cfg(unix)]
    {
        // SAFETY: `kill(2)` with a negative pid signals a process group. The pid
        // is our own build child's -- a fresh group leader from
        // isolate_process_group -- so this can only reach that group.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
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

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // Own group so cancel() can kill the whole tree (see isolate_process_group).
    isolate_process_group(&mut command);
    let mut child = command.spawn().map_err(&spawn_err)?;

    // Take the pipe ends before parking the child so the reader threads own them
    // independently of the slot; draining concurrently prevents a full pipe
    // buffer from blocking the child (and thus our try_wait loop). The readers
    // append into shared buffers so output stays readable even if we have to
    // detach them on the bounded-join timeout below.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    cancel.park(child)?;

    let stdout_buf = Arc::new(Mutex::new(Vec::new()));
    let stderr_buf = Arc::new(Mutex::new(Vec::new()));
    let stdout_reader = {
        let sink = Arc::clone(&stdout_buf);
        std::thread::spawn(move || drain_pipe_into(stdout_pipe, sink))
    };
    let stderr_reader = {
        let sink = Arc::clone(&stderr_buf);
        std::thread::spawn(move || drain_pipe_into(stderr_pipe, sink))
    };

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

    // Reap the child out of the slot, then bounded-wait for the readers to hit
    // EOF before collecting output. The child has exited, but a grandchild (e.g.
    // a dotnet build-server node) can inherit the pipe write-end and hold it
    // open, so an unconditional join could wedge this worker. Wait briefly, then
    // read whatever the readers captured; partial output on the timeout path is
    // acceptable (the result is reported either way).
    let _ = cancel.unpark();
    let reader_deadline = std::time::Duration::from_secs(2);
    let reader_start = std::time::Instant::now();
    while (!stdout_reader.is_finished() || !stderr_reader.is_finished())
        && reader_start.elapsed() < reader_deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    if stdout_reader.is_finished() {
        let _ = stdout_reader.join();
    }
    if stderr_reader.is_finished() {
        let _ = stderr_reader.join();
    }
    let stdout = std::mem::take(&mut *stdout_buf.lock().unwrap_or_else(|err| err.into_inner()));
    let stderr = std::mem::take(&mut *stderr_buf.lock().unwrap_or_else(|err| err.into_inner()));

    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }

    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Read a child pipe to EOF, appending into `sink` as chunks arrive so partial
/// output stays readable if the caller detaches before EOF. Stops on EOF, any
/// read error, a `None` pipe, or a poisoned sink. Runs on a helper thread so the
/// parent never blocks on a full pipe buffer.
fn drain_pipe_into<R: std::io::Read>(pipe: Option<R>, sink: Arc<Mutex<Vec<u8>>>) {
    if let Some(mut pipe) = pipe {
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => match sink.lock() {
                    Ok(mut sink) => sink.extend_from_slice(&buf[..n]),
                    Err(_) => break,
                },
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Platform builds (File > Build...): shell out to the `acacia` CLI, streaming
// its output into the editor's Tasks + Console panels. The editor cannot drive
// the build pipeline in-process -- `acacia-cli` depends on `acacia-editor` (its
// `acacia editor` subcommand), so a reverse dependency would cycle -- so it
// spawns the `acacia` binary and pipes it. Piping is also what lets the 14-step
// build output stream into the Console line-by-line.
// ---------------------------------------------------------------------------

/// Parameters for a background platform build, prepared on the UI thread and
/// consumed by the worker. Mirrors [`BuildScriptsParams`].
#[derive(Clone, Debug)]
pub struct PlatformBuildParams {
    /// Absolute path to the open project's root directory.
    pub project_dir: PathBuf,
    /// Resolved path to the `acacia` CLI binary to invoke.
    pub acacia_bin: PathBuf,
    /// CLI target token, e.g. `macos`, `web`, `android`, `ios`, `ios-sim`.
    pub target: String,
    /// CLI profile token: `dev` or `release`.
    pub profile: String,
    /// When true, invoke `acacia run` (build + deploy + launch) instead of
    /// `acacia build`. Only Android supports run today; the UI gates this.
    pub run: bool,
}

/// Successful platform-build outcome, summarised for the completion console line.
#[derive(Clone, Debug)]
pub struct PlatformBuildSummary {
    /// Human-readable "<verb> <target> (<profile>)" describing what was built.
    pub label: String,
}

/// Why a platform build did not succeed. Kept separate from [`EditorProjectError`]
/// (whose vocabulary is dotnet/script-build specific) so the platform-build path
/// owns its own errors.
#[derive(Debug)]
pub enum PlatformBuildError {
    /// No project is open.
    NoOpenProject,
    /// The `acacia` CLI binary could not be located.
    CliNotFound(String),
    /// The CLI process could not be spawned.
    Spawn(String),
    /// The build was cancelled via the shared cancel handle.
    Cancelled,
    /// The CLI exited non-zero.
    Failed { code: Option<i32> },
}

impl std::fmt::Display for PlatformBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOpenProject => write!(f, "No project is open."),
            Self::CliNotFound(detail) => write!(f, "{detail}"),
            Self::Spawn(detail) => write!(f, "Could not launch the acacia CLI: {detail}"),
            Self::Cancelled => write!(f, "Build cancelled."),
            Self::Failed { code: Some(code) } => {
                write!(f, "Build failed (acacia exited with code {code}).")
            }
            Self::Failed { code: None } => write!(f, "Build failed."),
        }
    }
}

impl std::error::Error for PlatformBuildError {}

/// Validate the request and resolve the `acacia` binary on the UI thread, before
/// any worker is spawned, so a missing project or CLI surfaces in the Build window
/// rather than as a failed job.
pub fn prepare_platform_build_params(
    project_path: &str,
    target: &str,
    profile: &str,
    run: bool,
) -> Result<PlatformBuildParams, PlatformBuildError> {
    if project_path.is_empty() {
        return Err(PlatformBuildError::NoOpenProject);
    }
    let acacia_bin = resolve_acacia_binary()?;
    Ok(PlatformBuildParams {
        project_dir: PathBuf::from(project_path),
        acacia_bin,
        target: target.to_string(),
        profile: profile.to_string(),
        run,
    })
}

/// Locate the `acacia` CLI: prefer the binary next to the running editor (the same
/// `target/<profile>/` dir in a dev run, the same install dir when installed -- so
/// it matches this editor's build/branch), then fall back to `acacia` on `PATH`.
fn resolve_acacia_binary() -> Result<PathBuf, PlatformBuildError> {
    let exe_name = if cfg!(windows) {
        "acacia.exe"
    } else {
        "acacia"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    if let Some(path) = which_on_path(exe_name) {
        return Ok(path);
    }
    Err(PlatformBuildError::CliNotFound(
        "could not find the `acacia` CLI (looked next to the editor and on PATH); \
         build it with `cargo build -p acacia-cli` or install it with \
         `cargo install --path crates/acacia-cli`"
            .to_string(),
    ))
}

/// Minimal `which`: the first `PATH` entry containing an executable file `name`.
fn which_on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        candidate.is_file().then_some(candidate)
    })
}

/// Run `acacia build` (or `acacia run`) for the requested target/profile, streaming
/// each output line to `on_line` as it arrives and killing the child if `cancel`
/// is tripped. Safe to call on a background thread; the success summary is returned
/// for the UI thread to log and resolve the job.
pub fn run_platform_build_blocking(
    params: &PlatformBuildParams,
    cancel: &BuildCancelHandle,
    on_line: impl FnMut(String),
) -> Result<PlatformBuildSummary, PlatformBuildError> {
    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }
    let subcommand = if params.run { "run" } else { "build" };
    let mut command = Command::new(&params.acacia_bin);
    command
        .arg(subcommand)
        .arg("--project")
        .arg(&params.project_dir)
        .arg("--target")
        .arg(&params.target)
        .arg("--profile")
        .arg(&params.profile)
        .current_dir(&params.project_dir);

    let status = run_streaming_command(command, cancel, on_line)?;
    if !status.success() {
        return Err(PlatformBuildError::Failed {
            code: status.code(),
        });
    }
    let verb = if params.run { "ran" } else { "built" };
    Ok(PlatformBuildSummary {
        label: format!("{verb} {} ({})", params.target, params.profile),
    })
}

/// Spawn `command`, park its child in `cancel` so the UI thread can kill it, and
/// stream its merged stdout+stderr to `on_line` line-by-line until it exits. The
/// streaming sibling of [`run_cancellable_command`] (which buffers instead).
/// Returns the exit status, or [`PlatformBuildError::Cancelled`] if the handle was
/// tripped (the child is killed and reaped before returning).
fn run_streaming_command(
    mut command: Command,
    cancel: &BuildCancelHandle,
    mut on_line: impl FnMut(String),
) -> Result<std::process::ExitStatus, PlatformBuildError> {
    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // Own group so cancel() can kill the whole tree (see isolate_process_group).
    isolate_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    cancel
        .park(child)
        .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?;

    // Both pipes feed one channel so lines surface in arrival order and `on_line`
    // need not be `Sync`; reader threads own the pipe ends, draining concurrently
    // so a full pipe buffer cannot block the try_wait loop.
    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    let out_tx = line_tx.clone();
    let stdout_reader = std::thread::spawn(move || stream_pipe_lines(stdout_pipe, out_tx));
    let stderr_reader = std::thread::spawn(move || stream_pipe_lines(stderr_pipe, line_tx));

    let status = loop {
        while let Ok(line) = line_rx.try_recv() {
            on_line(line);
        }
        let exited = {
            let mut guard = cancel
                .child
                .lock()
                .map_err(|_| PlatformBuildError::Spawn("cancel handle poisoned".to_string()))?;
            match guard.as_mut() {
                Some(child) => child
                    .try_wait()
                    .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?,
                None => None,
            }
        };
        if let Some(status) = exited {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };

    let _ = cancel.unpark();
    // Bounded wait for a clean EOF instead of an unconditional join. The child
    // has exited and been reaped, but a grandchild can inherit the pipe
    // write-end and hold it open (notably the `adb` daemon `acacia run` forks),
    // so a reader's `lines()` would never see EOF and an unconditional join would
    // wedge this worker forever -- stranding the Tasks job as Running with
    // is_building stuck true. Wait briefly for the readers to drain, then detach
    // them and proceed; the only thing lost on the timeout path is a few trailing
    // log lines from the leaked grandchild. Dropping `line_rx` below makes each
    // detached reader exit on its next send.
    let reader_deadline = std::time::Duration::from_secs(2);
    let reader_start = std::time::Instant::now();
    while (!stdout_reader.is_finished() || !stderr_reader.is_finished())
        && reader_start.elapsed() < reader_deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    if stdout_reader.is_finished() {
        let _ = stdout_reader.join();
    }
    if stderr_reader.is_finished() {
        let _ = stderr_reader.join();
    }
    // Flush lines that arrived between the final drain and the readers closing.
    while let Ok(line) = line_rx.try_recv() {
        on_line(line);
    }

    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }
    Ok(status)
}

/// Read a child pipe line-by-line, forwarding each line over `tx`. Stops on EOF,
/// any read error, or once the receiver is gone. Runs on a helper thread so the
/// worker never blocks on a full pipe buffer.
fn stream_pipe_lines<R: std::io::Read>(pipe: Option<R>, tx: std::sync::mpsc::Sender<String>) {
    use std::io::BufRead;
    if let Some(pipe) = pipe {
        let reader = std::io::BufReader::new(pipe);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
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
    let package_defines = managed_package_defines_for_manifest(&manifest)?;
    // Raw workspace runs rebuild the editor-side .NET projects before compiling
    // user scripts. Bundled app runs consume the bundled DLLs instead; rebuilding
    // repo-hosted helper projects from an app process runs into macOS document
    // access boundaries and is not part of the packaged editor contract.
    let mut editor_dotnet_tools = resolve_editor_dotnet_tools();
    if editor_dotnet_tools
        .as_ref()
        .is_none_or(EditorDotnetTools::can_rebuild_workspace_projects)
    {
        ensure_source_generator_dll(cancel, project_dir)?;
        ensure_editor_engine_dll(cancel, project_dir)?;
        editor_dotnet_tools = resolve_editor_dotnet_tools();
    }
    refresh_directory_build_props(project_dir, editor_dotnet_tools.as_ref(), &package_defines)?;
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
        .arg("-p:UseSharedCompilation=false")
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            &package_defines,
        ))
        .current_dir(project_dir)
        .env("PWD", project_dir);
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
        editor_dotnet_tools.as_ref(),
        cancel,
    )?;

    let (behaviors, descriptor_status) = load_script_behavior_manifest(project_dir)?;
    // The scanner just ran and would have failed the build above on a hard
    // descriptor-load error, but a behaviour-without-descriptor mismatch can still
    // slip through (e.g. a partial/older output). Surface it on the success line so
    // the user knows why the freshly built scripts show no inspector fields.
    let descriptor_warning =
        descriptor_status_console(&descriptor_status, !behaviors.is_empty()).map(|(_, msg)| msg);
    Ok(BuildOutcome {
        info_message: format!("C# scripts built to {}.", output_dir.display()),
        output_dir,
        behaviors,
        descriptor_warning,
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
    if let Some(warning) = outcome.descriptor_warning {
        state.report_warn(warning, "scripting");
    }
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
    let assets = load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Full)?;
    let stale_source_paths = stale_source_paths_from_assets(&assets);
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    let imported = import_project_asset_sources(state, stale_source_paths)?;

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

fn stale_source_paths_from_assets(assets: &[AssetEntry]) -> Vec<String> {
    let mut stale_source_paths = assets
        .iter()
        .filter(|asset| asset.lifecycle_state == AssetLifecycleState::ImportStale)
        .map(|asset| source_path_from_registry_path(&asset.path))
        .collect::<Vec<_>>();
    stale_source_paths.sort();
    stale_source_paths.dedup();
    stale_source_paths
}

fn import_project_asset_sources(
    state: &mut EditorState,
    source_paths: Vec<String>,
) -> Result<Vec<AssetId>, EditorProjectError> {
    let mut imported = Vec::new();
    for source_path in source_paths {
        imported.push(import_project_asset(state, &source_path, true)?);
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

struct LoadedWorld {
    relative_path: String,
    node_file: NodeFile,
}

fn load_startup_world(
    project_dir: &Path,
    manifest: &ProjectManifest,
) -> Result<Option<LoadedWorld>, EditorProjectError> {
    let Some(world_path) = &manifest.build.startup_world else {
        return Ok(None);
    };

    let (world_path, world_file) = existing_project_relative_file(project_dir, world_path)?;
    let content = read_node_file(&world_file)?;
    let node_file: NodeFile = toml::from_str(&content).map_err(acacia_node::NodeError::from)?;
    Ok(Some(LoadedWorld {
        relative_path: world_path,
        node_file,
    }))
}

/// Load an arbitrary project-relative world file (`World.Open` / switch active
/// world). Returns the normalized path plus the parsed `NodeFile`.
pub fn load_project_world_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, NodeFile), EditorProjectError> {
    let (world_path, world_file) = existing_project_relative_file(project_dir, relative_path)?;
    let content = read_node_file(&world_file)?;
    let node_file: NodeFile = toml::from_str(&content).map_err(acacia_node::NodeError::from)?;
    Ok((world_path, node_file))
}

fn nodes_from_file(node_file: NodeFile) -> Vec<Node> {
    let format_version = node_file.header.format_version;
    node_file
        .nodes
        .into_iter()
        .map(|node| Node::from_node_data(node, format_version))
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
    let (mut registry, mut changed) = read_asset_registry_canonicalized(&registry_path)?;
    if reconcile_source_assets(project_dir, &mut registry)? {
        changed = true;
    }
    if changed {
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
    "html",
    "css",
];

/// Reconcile the registry with the project's `assets/` tree: register any
/// source asset files that exist on disk but are absent from the registry, and
/// stamp canonical source-asset metadata where the editor owns that contract.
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
        match canonical_source_asset_type(&relative) {
            Some(type_name) => {
                if registry
                    .lookup_by_path(&relative)
                    .and_then(|entry| entry.type_name.as_deref())
                    != Some(type_name)
                {
                    registry.register_with_type(&relative, type_name);
                    changed = true;
                }
            }
            None => {
                if registry.lookup_by_path(&relative).is_none() {
                    registry.register(&relative);
                    changed = true;
                }
            }
        }
    }
    Ok(changed)
}

fn canonical_source_asset_type(path: &str) -> Option<&'static str> {
    match Path::new(path).extension().and_then(|value| value.to_str()) {
        Some("acacia") => Some("Node"),
        Some("css") => Some("CSS"),
        _ => None,
    }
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
    let (registry, changed) = read_asset_registry_canonicalized(&registry_path)?;
    if changed {
        write_asset_registry(&registry_path, &registry)?;
    }
    let mut pipeline = importer_registry_for_project(project_dir, PlatformProfile::default())?
        .into_pipeline(project_dir, &cache_dir);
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

fn importer_registry_for_project(
    project_dir: &Path,
    profile: PlatformProfile,
) -> Result<ImporterRegistry, EditorProjectError> {
    let manifest = ProjectManifest::load(project_dir)?;
    let packages = manifest.resolve_engine_packages()?;
    Ok(ImporterRegistry::with_profile_and_packages(
        profile, &packages,
    ))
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
    Ok(read_asset_registry_canonicalized(registry_path)?.0)
}

fn read_asset_registry_canonicalized(
    registry_path: &Path,
) -> Result<(AssetRegistry, bool), EditorProjectError> {
    if !registry_path.exists() {
        return Ok((AssetRegistry::new(), false));
    }

    let registry = AssetRegistry::from_toml(&std::fs::read_to_string(registry_path)?)?;
    canonicalize_editor_asset_registry(registry)
}

fn write_asset_registry(
    registry_path: &Path,
    registry: &AssetRegistry,
) -> Result<(), EditorProjectError> {
    write_project_file_atomically(registry_path, registry.to_toml()?.as_bytes())?;
    Ok(())
}

fn canonicalize_editor_asset_registry(
    registry: AssetRegistry,
) -> Result<(AssetRegistry, bool), EditorProjectError> {
    let mut changed = false;
    let mut entries = registry.all_entries().to_vec();
    for entry in &mut entries {
        let Some(key) = entry.key.as_ref() else {
            continue;
        };
        if key.scheme() != "project" {
            continue;
        }
        let mut canonical_path = key.path_without_scheme().to_string();
        if let Some(fragment) = key.fragment() {
            canonical_path.push('#');
            canonical_path.push_str(fragment);
        }
        if entry.path != canonical_path {
            entry.path = canonical_path;
            changed = true;
        }
    }
    if changed {
        Ok((registry_from_entries(entries)?, true))
    } else {
        Ok((registry, false))
    }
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
    inspector_fields.extend(animation_clip_inspector_fields(project_dir, &entry.path));
    inspector_fields.extend(data_inspector_fields(
        project_dir,
        &entry.path,
        data_manifest,
    ));
    inspector_fields.extend(import_inspector_fields(project_dir, &entry.path));
    inspector_fields.extend(video_inspector_fields(project_dir, &entry.path, &kind));
    inspector_fields.extend(timeline_inspector_fields(project_dir, &entry.path));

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
    // Materials and timelines own dedicated inspector sections and Kind handling;
    // they are never relabelled as generic data types.
    (!is_material_type(&type_header) && !is_timeline_type(&type_header)).then_some(type_header)
}

/// Build read-only preview metadata for a video source or imported `VideoClip`.
///
/// The editor deliberately does not expose import knobs here: the current video
/// importer has no user-editable settings, so preview rows are metadata only.
#[cfg(feature = "editor-package-acacia-video")]
fn video_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
    kind: &str,
) -> Vec<InspectorField> {
    let source_path = source_path_from_registry_path(registry_path);
    let extension = Path::new(&source_path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    // An `.avi` source is a video even before the asset DB has stamped it
    // `VideoClip` (the importer claims `.avi`), so admit it by extension too;
    // the body below sniffs the actual container bytes. `.gif` is deliberately
    // not admitted here: it is owned by the image importer (kind `Sprite`) and
    // is inspected as an image, not a video.
    if kind != "VideoClip" && extension != "avi" {
        return Vec::new();
    }

    let Some(source_file) = resolve_asset_source_file(project_dir, &source_path)
        .ok()
        .flatten()
    else {
        return vec![InspectorField::new(
            "Video Preview",
            "Status",
            "Source file missing",
        )];
    };
    let Ok(bytes) = std::fs::read(&source_file) else {
        return vec![InspectorField::new(
            "Video Preview",
            "Status",
            "Source file could not be read",
        )];
    };

    let clip = if bytes.starts_with(acacia_video::BAKED_MAGIC) {
        acacia_video::parse_baked(&bytes)
    } else if bytes.starts_with(b"GIF8") {
        acacia_video::VideoClip::from_gif_bytes(&bytes)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        acacia_video::VideoClip::from_avi_bytes(&bytes)
    } else {
        return vec![InspectorField::new(
            "Video Preview",
            "Status",
            "Unsupported video container",
        )];
    };

    match clip {
        Ok(clip) => {
            let audio = clip.audio.as_ref().map_or_else(
                || "No".to_string(),
                |track| {
                    format!(
                        "Yes, {} Hz, {} channel{}, {} samples",
                        track.sample_rate,
                        track.channels,
                        if track.channels == 1 { "" } else { "s" },
                        track.samples.len()
                    )
                },
            );
            vec![
                InspectorField::new("Video Preview", "Status", "Ready"),
                InspectorField::new("Video Preview", "Codec", format!("{:?}", clip.codec)),
                InspectorField::new(
                    "Video Preview",
                    "Resolution",
                    format!("{} x {}", clip.width, clip.height),
                ),
                InspectorField::new(
                    "Video Preview",
                    "Duration",
                    format!("{:.3} s", clip.duration),
                ),
                InspectorField::new("Video Preview", "Frames", clip.frames.len().to_string()),
                InspectorField::new(
                    "Video Preview",
                    "Frame Rate",
                    format!("{:.3} fps", clip.frame_rate),
                ),
                InspectorField::new("Video Preview", "Audio", audio),
            ]
        }
        Err(err) => vec![InspectorField::new(
            "Video Preview",
            "Status",
            format!("Decode failed: {err}"),
        )],
    }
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
        fixed_size: false,
        // Material texture slots carry the canonical target catalog key so the
        // picker stays typed instead of falling back to every asset.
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

    // Material, timeline, and engine animation-clip headers are owned by their
    // dedicated inspector sections; never double up on generic data rows.
    if is_material_type(&type_header)
        || is_timeline_type(&type_header)
        || is_animation_clip_data_type(&type_header)
    {
        return Vec::new();
    }

    match manifest.lookup(&type_header) {
        Some(schema) => data_schema_inspector_fields(schema, &table),
        // An engine-defined type can never appear in the project's script manifest
        // (the `DataAssetGenerator` only harvests the game's own source), so the
        // "Run Build Scripts" advice would never clear. Show an accurate engine-type
        // hint instead. A non-engine miss keeps the script-build prompt.
        None if is_engine_data_type(&type_header) => {
            vec![engine_data_hint_field(&type_header)]
        }
        None => vec![data_hint_field(&type_header, manifest.is_empty())],
    }
}

/// Whether `type_header` names an engine-defined `AcaciaData` type. Engine data
/// types live in the `Acacia.Engine` namespace, so a fully-qualified header under
/// that namespace is engine-side and will never be harvested into a project's
/// script manifest — a `Build Scripts` prompt for it never clears.
fn is_engine_data_type(type_header: &str) -> bool {
    type_header.starts_with("Acacia.Engine.")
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

fn animation_clip_inspector_fields(project_dir: &Path, registry_path: &str) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };
    match type_header.as_str() {
        ANIMATION_CLIP_2D_DATA_TYPE => animation_clip2d_inspector_fields(&table),
        ANIMATION_CLIP_3D_DATA_TYPE => animation_clip3d_inspector_fields(&table),
        _ => Vec::new(),
    }
}

fn animation_clip2d_inspector_fields(table: &toml::Table) -> Vec<InspectorField> {
    let frames = table
        .get("frames")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = timeline_number_f64(table.get("frame_duration"));
    let duration = animation_clip2d_duration(&frames, frame_duration);
    let mut rows = vec![
        InspectorField::new("Animation Clip", "Status", "Sprite clip"),
        InspectorField::new(
            "Animation Clip",
            "Schema",
            toml_string_or_empty(table, "schema"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Name",
            toml_string_or_empty(table, "name"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Frame Duration",
            format_seconds(frame_duration),
        ),
        InspectorField::new("Animation Clip", "Frames", frames.len().to_string()),
        InspectorField::new("Animation Clip", "Duration", format_seconds(duration)),
        InspectorField::new(
            "Animation Clip",
            "Loop Mode",
            toml_string_or_empty(table, "loop_mode"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Direction",
            toml_string_or_empty(table, "direction"),
        ),
    ];
    for (index, frame) in frames.iter().enumerate() {
        let Some(frame) = frame.as_table() else {
            continue;
        };
        let sprite = frame
            .get("sprite")
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        let custom_duration = frame
            .get("duration")
            .map(|value| format!(" ({})", format_seconds(timeline_number_f64(Some(value)))));
        rows.push(InspectorField::new(
            "Animation Clip",
            format!("Frame {index}"),
            format!("{}{}", sprite, custom_duration.unwrap_or_default()),
        ));
    }
    rows
}

fn animation_clip3d_inspector_fields(table: &toml::Table) -> Vec<InspectorField> {
    let bone_tracks = table
        .get("tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    vec![
        InspectorField::new("Animation Clip", "Status", "Editable animation clip"),
        InspectorField::new(
            "Animation Clip",
            "Schema",
            toml_string_or_empty(table, "schema"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Name",
            toml_string_or_empty(table, "name"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Duration",
            format_seconds(timeline_number_f64(table.get("duration"))),
        ),
        InspectorField::new(
            "Animation Clip",
            "Sample Rate",
            format!(
                "{} Hz",
                trim_float(timeline_number_f64(table.get("sample_rate")))
            ),
        ),
        InspectorField::new(
            "Animation Clip",
            "Loop Mode",
            toml_string_or_empty(table, "loop_mode"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Skeleton",
            toml_scalar_string(table.get("skeleton")),
        ),
        InspectorField::new("Animation Clip", "Bone Tracks", bone_tracks.to_string()),
        InspectorField::new("Animation Clip", "Morph Tracks", morph_tracks.to_string()),
    ]
}

fn animation_clip2d_duration(frames: &[toml::Value], frame_duration: f64) -> f64 {
    if frames.is_empty() {
        return 0.0;
    }
    frames
        .iter()
        .filter_map(toml::Value::as_table)
        .map(|frame| {
            frame
                .get("duration")
                .map(|value| timeline_number_f64(Some(value)))
                .unwrap_or(frame_duration.max(0.0))
        })
        .sum()
}

fn toml_string_or_empty(table: &toml::Table, key: &str) -> String {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn toml_scalar_string(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::String(value)) => value.clone(),
        Some(toml::Value::Integer(value)) => value.to_string(),
        Some(toml::Value::Float(value)) => trim_float(*value),
        Some(toml::Value::Boolean(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn format_seconds(value: f64) -> String {
    format!("{} s", trim_float(value))
}

fn trim_float(value: f64) -> String {
    let mut text = format!("{value:.6}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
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
        fixed_size: false,
        // `AssetRef<T>` fields now appear in the harvested schema, so
        // `asset_type_for_field` pulls the descriptor key (the target asset's
        // catalog key) out for the reference picker to filter by kind. Bare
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

/// The read-only row shown for an engine-defined data type. Unlike
/// [`data_hint_field`], it does NOT point the user at Build Scripts: an engine
/// type is never harvested into the project's script manifest, so a build would
/// not produce editable rows for it.
fn engine_data_hint_field(type_header: &str) -> InspectorField {
    let value =
        format!("'{type_header}' is an engine-defined data type with no editable schema here.");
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
        #[cfg(feature = "editor-package-acacia-audio")]
        ImportKind::Audio => crate::import_fields::audio_import_fields(),
        #[cfg(not(feature = "editor-package-acacia-audio"))]
        ImportKind::Audio => return Vec::new(),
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
        #[cfg(feature = "editor-package-acacia-audio")]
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
        #[cfg(not(feature = "editor-package-acacia-audio"))]
        ImportKind::Audio => None,
    }
}

#[cfg(not(feature = "editor-package-acacia-video"))]
fn video_inspector_fields(
    _project_dir: &Path,
    _registry_path: &str,
    _kind: &str,
) -> Vec<InspectorField> {
    Vec::new()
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
#[cfg(feature = "editor-package-acacia-audio")]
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
        fixed_size: false,
        // Import-settings fields are never asset references.
        asset_type: None,
    }
}

/// Read a TOML value that may be encoded as either a float or an integer literal
/// (the timeline writer emits floats, but a hand-edited document may use a bare
/// integer for a whole-second time) as an `f64`. Absent/other types read as 0.
fn timeline_number_f64(value: Option<&toml::Value>) -> f64 {
    value
        .and_then(toml::Value::as_float)
        .or_else(|| value.and_then(toml::Value::as_integer).map(|v| v as f64))
        .unwrap_or(0.0)
}

/// `f32` view of [`timeline_number_f64`], for the panel's lane layout (Slint
/// `float` is 32-bit). The inspector formats from the `f64` so the displayed
/// duration always matches the value authored on disk.
fn timeline_number(value: Option<&toml::Value>) -> f32 {
    timeline_number_f64(value) as f32
}

/// Parse the `[[tracks]]` structure out of a timeline `.acaciadata` document
/// table into flat track and clip lists (clips carry their lane's track id). Each
/// track reads `id`/`name`/`type`/`muted`/`locked`; each clip reads
/// `id`/`start`/`duration`. Shared by the Timeline inspector counts and the
/// Timeline panel view so both see exactly the same structure.
fn parse_timeline_tracks(table: &toml::Table) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
    let mut tracks = Vec::new();
    let mut clips = Vec::new();
    let Some(track_items) = table.get("tracks").and_then(toml::Value::as_array) else {
        return (tracks, clips);
    };
    for (index, track_value) in track_items.iter().enumerate() {
        let Some(track) = track_value.as_table() else {
            continue;
        };
        let id = track
            .get("id")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_string();
        // A track that omits its id still needs a stable lane key for its clips.
        let lane_id = if id.is_empty() {
            format!("track-{index}")
        } else {
            id
        };
        // Count only clips we actually surface (table entries), so the gutter
        // badge agrees with the clip list and the inspector's "Clips" total even
        // when a hand-edited document mixes non-table junk into the `clips` array.
        let clips_before = clips.len();
        if let Some(items) = track.get("clips").and_then(toml::Value::as_array) {
            for clip_value in items {
                let Some(clip) = clip_value.as_table() else {
                    continue;
                };
                clips.push(TimelineClipView {
                    id: clip
                        .get("id")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    track_id: lane_id.clone(),
                    start: timeline_number(clip.get("start")),
                    duration: timeline_number(clip.get("duration")),
                });
            }
        }
        tracks.push(TimelineTrackView {
            id: lane_id,
            name: track
                .get("name")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            type_name: track
                .get("type")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            binding: track
                .get("binding")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            binding_label: track
                .get("binding")
                .and_then(toml::Value::as_str)
                .filter(|binding| !binding.trim().is_empty())
                .map_or_else(
                    || "Unbound".to_string(),
                    |binding| format!("Bound: {binding}"),
                ),
            muted: track
                .get("muted")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            locked: track
                .get("locked")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            clip_count: clips.len() - clips_before,
        });
    }
    (tracks, clips)
}

/// Build the read-only "Timeline" inspector section for a timeline `.acaciadata`
/// (an editable `duration` row plus track/clip/marker/group counts). The fields
/// live at the top level of the data envelope, beside the `type = "Timeline"`
/// header. Returns no rows for any non-timeline asset so the generic Asset/Data
/// sections own those.
fn timeline_inspector_fields(project_dir: &Path, registry_path: &str) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };
    if !is_timeline_type(&type_header) {
        return Vec::new();
    }

    let duration = timeline_number_f64(table.get("duration"));
    let (tracks, clips) = parse_timeline_tracks(&table);
    let markers = table
        .get("markers")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let groups = table
        .get("groups")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);

    let mut duration_row = InspectorField::new("Timeline", "Duration", duration.to_string());
    duration_row.editable = true;
    duration_row.field_key = "duration".to_string();
    duration_row.editor_kind = "text".to_string();

    vec![
        InspectorField::new("Timeline", "Status", "Ready"),
        duration_row,
        InspectorField::new("Timeline", "Tracks", tracks.len().to_string()),
        InspectorField::new("Timeline", "Clips", clips.len().to_string()),
        InspectorField::new("Timeline", "Markers", markers.to_string()),
        InspectorField::new("Timeline", "Groups", groups.to_string()),
    ]
}

fn selected_timeline_asset_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<TimelinePanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if !is_timeline_type(&type_header) {
        return None;
    }
    let (tracks, clips) = parse_timeline_tracks(&table);
    Some(TimelinePanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Timeline Asset".to_string(),
        status_label: "Editable timeline asset; no live bindings selected".to_string(),
        editable: true,
        playback_enabled: false,
        duration: timeline_number(table.get("duration")),
        tracks,
        clips,
    })
}

fn animation_curve_key_value(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::Array(items)) => {
            let values = items
                .iter()
                .map(|item| match item {
                    toml::Value::Float(value) => trim_float(*value),
                    toml::Value::Integer(value) => value.to_string(),
                    toml::Value::String(value) => value.clone(),
                    toml::Value::Boolean(value) => value.to_string(),
                    _ => String::new(),
                })
                .collect::<Vec<_>>();
            format!("[{}]", values.join(", "))
        }
        Some(toml::Value::Float(value)) => trim_float(*value),
        Some(toml::Value::Integer(value)) => value.to_string(),
        Some(toml::Value::String(value)) => value.clone(),
        Some(toml::Value::Boolean(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn animation_clip3d_curve_keys(
    curve: Option<&toml::Table>,
    lane_index: usize,
    source_prefix: &str,
) -> Vec<AnimationKeyView> {
    let Some(curve) = curve else {
        return Vec::new();
    };
    let Some(keyframes) = curve.get("keyframes").and_then(toml::Value::as_array) else {
        return Vec::new();
    };
    let mut parsed = keyframes
        .iter()
        .enumerate()
        .filter_map(|(source_index, keyframe)| {
            let keyframe = keyframe.as_table()?;
            Some((
                source_index,
                timeline_number(keyframe.get("time")),
                animation_curve_key_value(keyframe.get("value")),
            ))
        })
        .collect::<Vec<_>>();
    parsed.sort_by(|left, right| left.1.total_cmp(&right.1));

    parsed
        .iter()
        .enumerate()
        .map(|(index, (source_index, time, value))| {
            let next_time = parsed
                .get(index + 1)
                .map(|(_, next_time, _)| *next_time)
                .unwrap_or(*time);
            AnimationKeyView {
                index,
                lane_index,
                label: format!("Key {index}"),
                value: value.clone(),
                source: format!("{source_prefix}.keyframes[{source_index}]"),
                time: *time,
                duration: (next_time - *time).max(0.0),
            }
        })
        .collect()
}

fn animation_clip3d_push_curve_lane(
    lanes: &mut Vec<AnimationLaneView>,
    id: String,
    group: String,
    name: String,
    value_kind: String,
    curve: Option<&toml::Table>,
    source_prefix: String,
) {
    let lane_index = lanes.len();
    let keys = animation_clip3d_curve_keys(curve, lane_index, &source_prefix);
    lanes.push(AnimationLaneView {
        index: lane_index,
        id,
        group,
        name,
        value_kind,
        summary: format!("{} keys", keys.len()),
        keys,
    });
}

fn animation_clip3d_lanes(table: &toml::Table) -> Vec<AnimationLaneView> {
    let mut lanes = Vec::new();

    if let Some(tracks) = table.get("tracks").and_then(toml::Value::as_array) {
        for (track_index, track) in tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let bone_index = track
                .get("bone_index")
                .and_then(toml::Value::as_integer)
                .unwrap_or(track_index as i64);
            let group = format!("Bone {bone_index}");
            for (field, label, kind) in [
                ("translations", "Translation", "Vec3Curve"),
                ("rotations", "Rotation", "QuatCurve"),
                ("scales", "Scale", "Vec3Curve"),
            ] {
                animation_clip3d_push_curve_lane(
                    &mut lanes,
                    format!("bone-{bone_index}-{field}"),
                    group.clone(),
                    label.to_string(),
                    kind.to_string(),
                    track.get(field).and_then(toml::Value::as_table),
                    format!("tracks[{track_index}].{field}"),
                );
            }
        }
    }

    if let Some(morph_tracks) = table.get("morph_tracks").and_then(toml::Value::as_array) {
        for (track_index, track) in morph_tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let target_name = track
                .get("target_name")
                .and_then(toml::Value::as_str)
                .unwrap_or("Morph");
            animation_clip3d_push_curve_lane(
                &mut lanes,
                format!("morph-{track_index}-weights"),
                "Morph Targets".to_string(),
                target_name.to_string(),
                "FloatCurve".to_string(),
                track.get("weights").and_then(toml::Value::as_table),
                format!("morph_tracks[{track_index}].weights"),
            );
        }
    }

    if let Some(root_motion) = table.get("root_motion").and_then(toml::Value::as_table) {
        for (field, label, kind) in [
            ("translations", "Translation", "Vec3Curve"),
            ("rotations", "Rotation", "QuatCurve"),
        ] {
            animation_clip3d_push_curve_lane(
                &mut lanes,
                format!("root-motion-{field}"),
                "Root Motion".to_string(),
                label.to_string(),
                kind.to_string(),
                root_motion.get(field).and_then(toml::Value::as_table),
                format!("root_motion.{field}"),
            );
        }
    }

    lanes
}

fn selected_animation_clip3d_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != ANIMATION_CLIP_3D_DATA_TYPE {
        return None;
    }
    let bone_tracks = table
        .get("tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let sample_rate = timeline_number(table.get("sample_rate"));
    let duration = timeline_number(table.get("duration"));
    let mut lanes = animation_clip3d_lanes(&table);
    if lanes.is_empty() {
        lanes = vec![
            AnimationLaneView {
                index: 0,
                id: "bone-tracks".to_string(),
                group: "Skeleton".to_string(),
                name: "Bone Tracks".to_string(),
                value_kind: "AnimationTrack3D".to_string(),
                summary: format!("{bone_tracks} tracks"),
                keys: Vec::new(),
            },
            AnimationLaneView {
                index: 1,
                id: "morph-tracks".to_string(),
                group: "Curves".to_string(),
                name: "Morph Tracks".to_string(),
                value_kind: "AnimationCurve3D".to_string(),
                summary: format!("{morph_tracks} tracks"),
                keys: Vec::new(),
            },
        ];
    }
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Animation Clip3D".to_string(),
        status_label: format!(
            "Editable animation clip · {bone_tracks} bone tracks · {morph_tracks} morph tracks · {key_count} keys · {sample_rate} Hz"
        ),
        clip_kind: ANIMATION_CLIP_3D_DATA_TYPE.to_string(),
        editable: true,
        duration,
        frame_duration: 0.0,
        sample_rate,
        loop_mode: toml_string_or_empty(&table, "loop_mode"),
        direction: String::new(),
        lanes,
    })
}

fn selected_animation_clip2d_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != ANIMATION_CLIP_2D_DATA_TYPE {
        return None;
    }
    let frames = table
        .get("frames")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = timeline_number_f64(table.get("frame_duration"));
    let duration = animation_clip2d_duration(&frames, frame_duration) as f32;
    let mut start = 0.0_f32;
    let keys = frames
        .iter()
        .enumerate()
        .filter_map(|(index, frame)| {
            let frame = frame.as_table()?;
            let duration = frame
                .get("duration")
                .map(|value| timeline_number_f64(Some(value)))
                .unwrap_or(frame_duration.max(0.0)) as f32;
            let source = frame
                .get("sprite")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let key = AnimationKeyView {
                index,
                lane_index: 0,
                label: format!("Frame {index}"),
                value: animation_sprite_value_label(&source),
                source,
                time: start,
                duration,
            };
            start += duration;
            Some(key)
        })
        .collect::<Vec<_>>();
    let lanes = vec![AnimationLaneView {
        index: 0,
        id: "sprite".to_string(),
        group: "SpriteRenderer2D".to_string(),
        name: "Sprite".to_string(),
        value_kind: "AssetRef<Sprite>".to_string(),
        summary: format!("{} sprite keys", keys.len()),
        keys,
    }];
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Animation Clip2D".to_string(),
        status_label: format!("Editable sprite clip · {key_count} keys"),
        clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
        editable: true,
        duration,
        frame_duration: frame_duration as f32,
        sample_rate: if frame_duration > 0.0 {
            (1.0 / frame_duration) as f32
        } else {
            0.0
        },
        loop_mode: toml_string_or_empty(&table, "loop_mode"),
        direction: toml_string_or_empty(&table, "direction"),
        lanes,
    })
}

fn animation_sprite_value_label(source: &str) -> String {
    source
        .rsplit_once("#sprite/")
        .map(|(_, name)| name)
        .or_else(|| source.rsplit('/').next())
        .unwrap_or(source)
        .to_string()
}

fn selected_animation_asset_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    selected_animation_clip2d_view(asset, project_dir)
        .or_else(|| selected_animation_clip3d_view(asset, project_dir))
}

fn node_label(node: &Node) -> String {
    if node.name.is_empty() {
        node.id.clone()
    } else {
        node.name.clone()
    }
}

fn animator2d_clip_id(node: &Node) -> Option<&str> {
    node.components
        .get("Animator2D")
        .and_then(toml::Value::as_table)
        .and_then(|component| component.get("Clip"))
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|clip| !clip.is_empty())
}

fn animation_node_error_view(
    node: &Node,
    clip_id: impl Into<String>,
    status_label: impl Into<String>,
) -> AnimationPanelView {
    AnimationPanelView {
        asset_id: clip_id.into(),
        asset_name: node_label(node),
        context_label: "Animator2D".to_string(),
        status_label: status_label.into(),
        clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
        editable: false,
        duration: 0.0,
        frame_duration: 0.0,
        sample_rate: 0.0,
        loop_mode: String::new(),
        direction: String::new(),
        lanes: Vec::new(),
    }
}

fn selected_animation_node_view(
    state: &EditorState,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let node = state.selected_node()?;
    let clip_id = animator2d_clip_id(node)?;
    let node_label = node_label(node);
    let Some(asset) = state.assets().iter().find(|asset| asset.id == clip_id) else {
        return Some(animation_node_error_view(
            node,
            clip_id,
            format!("Animator2D clip asset not found: {clip_id}"),
        ));
    };

    let Some(mut view) = selected_animation_clip2d_view(asset, project_dir) else {
        return Some(animation_node_error_view(
            node,
            asset.id.clone(),
            format!("Animator2D clip is not AnimationClip2D: {}", asset.path),
        ));
    };

    let key_count = view.lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    view.context_label = format!("Animator2D: {node_label}");
    view.status_label = format!("Node-bound sprite clip · {key_count} keys");
    view.editable = false;
    Some(view)
}

/// Parse the active asset selection into a [`TimelinePanelView`] when it is a
/// timeline asset. Returns `None` for any other selection (no asset, an unrelated
/// asset, an animation clip, or an unreadable file), in which case the Timeline
/// panel shows its empty state. Called by the service snapshot.
pub(crate) fn selected_timeline_view(state: &EditorState) -> Option<TimelinePanelView> {
    let asset = state.selected_asset()?;
    let project_dir = open_project_dir_from_state(state).ok()?;
    selected_timeline_asset_view(asset, &project_dir)
}

/// Parse the active selection into an [`AnimationPanelView`]. Direct
/// `AnimationClip2D`/`AnimationClip3D` asset selection opens the clip asset;
/// selected world nodes with an explicit `Animator2D.Clip` binding open the
/// bound `AnimationClip2D` in node context.
pub(crate) fn selected_animation_view(state: &EditorState) -> Option<AnimationPanelView> {
    let project_dir = open_project_dir_from_state(state).ok()?;
    state
        .selected_asset()
        .and_then(|asset| selected_animation_asset_view(asset, &project_dir))
        .or_else(|| selected_animation_node_view(state, &project_dir))
}

// ---------------------------------------------------------------------------
// Edit-time scrub preview sampler (M4)
//
// Given the selected timeline and a scrub time, produce the concrete transform
// values its tracks drive, so the shell can overlay them onto the editor's
// preview scene non-destructively. Evaluation is a pure function of (document,
// time): it mirrors the C# `TimelineSampler` clip-selection + local-time + blend
// math and reuses `acacia_animation::AnimationCurve` for the curve sampling, so
// the editor preview matches what `TimelinePlayer` produces at runtime without
// running CoreCLR. Only the three transform track types are previewed; other
// track types (activation, audio, method-call, ...) carry no transform value.
// ---------------------------------------------------------------------------

/// A clip parsed for sampling: its placement on the lane plus the value curve.
#[cfg(feature = "editor-package-acacia-timeline")]
struct TimelineSampleClip<V>
where
    V: serde::Serialize,
{
    start: f32,
    duration: f32,
    speed: f32,
    blend_in: f32,
    blend_out: f32,
    curve: AnimationCurve<V>,
}

/// Local time inside a clip after its speed multiplier (C# `ClipLocalTime`).
/// Zero-duration event clips report local time 0.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_clip_local_time(start: f32, duration: f32, speed: f32, time: f32) -> f32 {
    if duration <= 0.0 {
        0.0
    } else {
        (time - start) * speed
    }
}

/// Equality within the C# runtime's relative tolerance (`AcaciaMath.Approximately`:
/// `|a - b| < max(1e-6 * max(|a|, |b|), f32::EPSILON * 8)`). Used for zero-duration
/// clip membership so it agrees with `TimelineSampler` at non-trivial start times,
/// where an absolute `f32::EPSILON` would diverge (e.g. start = 5.0).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_approximately(a: f32, b: f32) -> bool {
    (a - b).abs() < (1e-6_f32 * a.abs().max(b.abs())).max(f32::EPSILON * 8.0)
}

/// Whether `time` falls within a clip's half-open `[start, start + duration)`
/// span (C# `FindActiveClips` membership). A zero-duration event clip is active
/// only at its exact start time (within the runtime's relative tolerance).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_clip_is_active(start: f32, duration: f32, time: f32) -> bool {
    if duration <= 0.0 {
        timeline_approximately(time, start)
    } else {
        time >= start && time < start + duration
    }
}

/// Blend weight a clip contributes at `time` (C# `ClipBlendWeight`): 1 inside the
/// clip, lifted/dropped by linear in/out ramps. The editor cannot yet author
/// non-linear blend-curve ramps, so ramps are sampled linearly here; once a clip
/// has no ramps (the default) the weight is exactly 1 and this is moot.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_clip_blend_weight(
    start: f32,
    duration: f32,
    blend_in: f32,
    blend_out: f32,
    time: f32,
) -> f32 {
    if duration <= 0.0 {
        return if timeline_approximately(time, start) {
            1.0
        } else {
            0.0
        };
    }
    let end = start + duration;
    if time < start || time >= end {
        return 0.0;
    }
    let mut weight = 1.0_f32;
    if blend_in > 0.0 {
        let into_clip = time - start;
        if into_clip < blend_in {
            weight = weight.min(into_clip / blend_in);
        }
    }
    if blend_out > 0.0 {
        let until_end = end - time;
        if until_end < blend_out {
            weight = weight.min(until_end / blend_out);
        }
    }
    weight
}

/// Parse a clip's `interpolation` key into a curve interpolation mode, defaulting
/// to `Linear` (the C# loader's default).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_interpolation_mode(clip: &toml::Table) -> InterpolationMode {
    match clip.get("interpolation").and_then(toml::Value::as_str) {
        Some("Step") => InterpolationMode::Step,
        Some("CubicSpline") => InterpolationMode::CubicSpline,
        _ => InterpolationMode::Linear,
    }
}

/// Read a fixed-length float vector from a keyframe `value` array.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_value_components(value: Option<&toml::Value>, expected: usize) -> Option<Vec<f32>> {
    let array = value?.as_array()?;
    if array.len() != expected {
        return None;
    }
    Some(
        array
            .iter()
            .map(|item| timeline_number(Some(item)))
            .collect(),
    )
}

/// Shared placement fields for a sample clip (everything but the typed curve).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_sample_clip_timing(clip: &toml::Table) -> (f32, f32, f32, f32, f32) {
    let start = timeline_number(clip.get("start"));
    let duration = timeline_number(clip.get("duration"));
    let speed = clip
        .get("speed")
        .and_then(toml::Value::as_float)
        .map_or(1.0, |speed| speed as f32);
    let blend_in = timeline_number(clip.get("blend_in"));
    let blend_out = timeline_number(clip.get("blend_out"));
    (start, duration, speed, blend_in, blend_out)
}

/// Parse a `TransformPosition`/`TransformScale` clip into a Vec3 sample clip.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_parse_vec3_clip(clip: &toml::Table) -> Option<TimelineSampleClip<Vec3>> {
    let keyframes_array = clip.get("keyframes")?.as_array()?;
    let mut keyframes = Vec::new();
    for keyframe in keyframes_array {
        let table = keyframe.as_table()?;
        let time = timeline_number(table.get("time"));
        let components = timeline_value_components(table.get("value"), 3)?;
        keyframes.push(Keyframe {
            time,
            value: Vec3::new(components[0], components[1], components[2]),
        });
    }
    if keyframes.is_empty() {
        return None;
    }
    let (start, duration, speed, blend_in, blend_out) = timeline_sample_clip_timing(clip);
    Some(TimelineSampleClip {
        start,
        duration,
        speed,
        blend_in,
        blend_out,
        curve: AnimationCurve::new(keyframes, timeline_interpolation_mode(clip)),
    })
}

/// Parse a `TransformRotation` clip into a quaternion sample clip.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_parse_quat_clip(clip: &toml::Table) -> Option<TimelineSampleClip<Quat>> {
    let keyframes_array = clip.get("keyframes")?.as_array()?;
    let mut keyframes = Vec::new();
    for keyframe in keyframes_array {
        let table = keyframe.as_table()?;
        let time = timeline_number(table.get("time"));
        let components = timeline_value_components(table.get("value"), 4)?;
        keyframes.push(Keyframe {
            time,
            value: Quat::from_xyzw(components[0], components[1], components[2], components[3]),
        });
    }
    if keyframes.is_empty() {
        return None;
    }
    let (start, duration, speed, blend_in, blend_out) = timeline_sample_clip_timing(clip);
    Some(TimelineSampleClip {
        start,
        duration,
        speed,
        blend_in,
        blend_out,
        curve: AnimationCurve::new(keyframes, timeline_interpolation_mode(clip)),
    })
}

/// Collect the (≤2) clips active on a track at `time`, in lane order, paired with
/// each clip's blend weight. The spec caps simultaneous overlap at two clips.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_active_clips<V>(
    clips: &[toml::Value],
    time: f32,
    parse: impl Fn(&toml::Table) -> Option<TimelineSampleClip<V>>,
) -> Vec<(TimelineSampleClip<V>, f32)>
where
    V: serde::Serialize,
{
    let mut active = Vec::new();
    for clip_value in clips {
        let Some(clip_table) = clip_value.as_table() else {
            continue;
        };
        let Some(clip) = parse(clip_table) else {
            continue;
        };
        if !timeline_clip_is_active(clip.start, clip.duration, time) {
            continue;
        }
        let weight = timeline_clip_blend_weight(
            clip.start,
            clip.duration,
            clip.blend_in,
            clip.blend_out,
            time,
        );
        // A clip ramped to weight 0 contributes nothing at runtime (the C#
        // blend pool early-returns on `weight <= 0`, leaving the prior pose), so
        // it must not emit a preview sample either. Dropping it here also keeps
        // the pooled total weight strictly positive downstream.
        if weight <= 0.0 {
            continue;
        }
        active.push((clip, weight));
        if active.len() == 2 {
            break;
        }
    }
    active
}

/// The `(sampled value, blend weight)` contributions a Vec3 (position/scale)
/// track posts at `time`: one per active clip (≤2), mirroring how the C# runtime
/// posts each clip to the per-`(entity, property)` blend pool. Empty when no clip
/// is active, so the node keeps its authored value.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_vec3_contributions(clips: &[toml::Value], time: f32) -> Vec<(Vec3, f32)> {
    timeline_active_clips(clips, time, timeline_parse_vec3_clip)
        .into_iter()
        .map(|(clip, weight)| {
            let local = timeline_clip_local_time(clip.start, clip.duration, clip.speed, time);
            (clip.curve.sample(local), weight)
        })
        .collect()
}

/// The `(sampled value, blend weight)` contributions a quaternion (rotation)
/// track posts at `time`. See [`timeline_vec3_contributions`].
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_quat_contributions(clips: &[toml::Value], time: f32) -> Vec<(Quat, f32)> {
    timeline_active_clips(clips, time, timeline_parse_quat_clip)
        .into_iter()
        .map(|(clip, weight)| {
            let local = timeline_clip_local_time(clip.start, clip.duration, clip.speed, time);
            (clip.curve.sample(local), weight)
        })
        .collect()
}

/// Weighted-mean accumulator for Vec3 (position/scale) contributions, mirroring
/// the C# `TimelineBlendCoordinator` Vec3 pool (`Sum(v * w) / Sum(w)`).
#[derive(Default)]
#[cfg(feature = "editor-package-acacia-timeline")]
struct TimelineVec3Pool {
    sum: Vec3,
    total: f32,
}

#[cfg(feature = "editor-package-acacia-timeline")]
impl TimelineVec3Pool {
    fn add(&mut self, value: Vec3, weight: f32) {
        self.sum += value * weight;
        self.total += weight;
    }

    fn value(&self) -> Option<Vec3> {
        (self.total > 0.0).then(|| self.sum / self.total)
    }
}

/// Chained weighted-slerp accumulator for quaternion (rotation) contributions,
/// mirroring the C# `TimelineBlendCoordinator` quaternion pool: each contribution
/// slerps the running result toward it by `w / (accum_w + w)`, in post order.
#[derive(Default)]
#[cfg(feature = "editor-package-acacia-timeline")]
struct TimelineQuatPool {
    accum: Quat,
    total: f32,
    seeded: bool,
}

#[cfg(feature = "editor-package-acacia-timeline")]
impl TimelineQuatPool {
    fn add(&mut self, value: Quat, weight: f32) {
        if !self.seeded {
            self.accum = value;
            self.total = weight;
            self.seeded = true;
        } else {
            let new_total = self.total + weight;
            // `new_total > 0`: weight-0 contributions are dropped upstream.
            self.accum = self.accum.slerp(value, weight / new_total);
            self.total = new_total;
        }
    }

    fn value(&self) -> Option<Quat> {
        self.seeded.then_some(self.accum)
    }
}

/// Find (or create, preserving first-seen order) the per-node pool for `node`.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_pool_for<'pools, P: Default>(
    pools: &'pools mut Vec<(String, P)>,
    node: &str,
) -> &'pools mut P {
    if let Some(index) = pools.iter().position(|(name, _)| name == node) {
        &mut pools[index].1
    } else {
        pools.push((node.to_string(), P::default()));
        &mut pools.last_mut().expect("just pushed").1
    }
}

/// Sample every transform track of a parsed timeline document at `time`, pooling
/// all same-`(node, component)` tracks exactly like the C# runtime's
/// `TimelineBlendCoordinator` -- position/scale take a weighted Vec3 mean, rotation
/// a chained weighted slerp in document (track-then-clip) order -- so two tracks
/// driving the same transform component of one node blend in the preview the way
/// they do at runtime instead of last-write-wins. Yields at most one edit per
/// `(node, component)`. Muted tracks and tracks without a binding are skipped.
#[cfg(feature = "editor-package-acacia-timeline")]
fn sample_timeline_table(table: &toml::Table, time: f32) -> Vec<TimelineSampleEdit> {
    let mut edits = Vec::new();
    let Some(tracks) = table.get("tracks").and_then(toml::Value::as_array) else {
        return edits;
    };
    let mut positions: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut scales: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut rotations: Vec<(String, TimelineQuatPool)> = Vec::new();
    for track_value in tracks {
        let Some(track) = track_value.as_table() else {
            continue;
        };
        if track
            .get("muted")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(node) = track.get("binding").and_then(toml::Value::as_str) else {
            continue;
        };
        let Some(clips) = track.get("clips").and_then(toml::Value::as_array) else {
            continue;
        };
        match track
            .get("type")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
        {
            "TransformPosition" => {
                let pool = timeline_pool_for(&mut positions, node);
                for (value, weight) in timeline_vec3_contributions(clips, time) {
                    pool.add(value, weight);
                }
            }
            "TransformScale" => {
                let pool = timeline_pool_for(&mut scales, node);
                for (value, weight) in timeline_vec3_contributions(clips, time) {
                    pool.add(value, weight);
                }
            }
            "TransformRotation" => {
                let pool = timeline_pool_for(&mut rotations, node);
                for (value, weight) in timeline_quat_contributions(clips, time) {
                    pool.add(value, weight);
                }
            }
            _ => {}
        }
    }
    for (node, pool) in positions {
        if let Some(value) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Position(value.to_array()),
            });
        }
    }
    for (node, pool) in scales {
        if let Some(value) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Scale(value.to_array()),
            });
        }
    }
    for (node, pool) in rotations {
        if let Some(value) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Rotation(value.to_array()),
            });
        }
    }
    edits
}

/// Sample the currently selected timeline asset at scrub time `time` (seconds),
/// returning the transform edits its tracks drive. Returns an empty vector when
/// the selection is not a timeline `.acaciadata` or cannot be read. Read-only:
/// it never mutates the editor state or the asset file.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) fn sample_selected_timeline(state: &EditorState, time: f32) -> Vec<TimelineSampleEdit> {
    let Some(asset) = state.selected_asset() else {
        return Vec::new();
    };
    let Ok(project_dir) = open_project_dir_from_state(state) else {
        return Vec::new();
    };
    let Some((type_header, table)) = read_data_document(&project_dir, &asset.path) else {
        return Vec::new();
    };
    if !is_timeline_type(&type_header) {
        return Vec::new();
    }
    sample_timeline_table(&table, time)
}

/// Fold sampled timeline values onto an authoring scene so the viewport can show
/// the scrubbed pose without mutating editor state. Each edit patches only its
/// own transform component (a position track leaves rotation/scale alone), so two
/// tracks driving different components of the same node compose; same-component
/// tracks are already weight-blended into one edit upstream by
/// [`sample_timeline_table`], so each `(node, component)` is patched once. Mirrors
/// the unique-name safety of
/// [`crate::host::overlay_live_transforms`]: a value is only applied to a node
/// whose name is unique in the scene AND that already carries a `transform_3d`
/// table, so an ambiguous binding never moves the wrong node and a 3D table is
/// never forced onto a general/2D node.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) fn apply_timeline_sample(scene: &mut NodeFile, edits: &[TimelineSampleEdit]) {
    if edits.is_empty() {
        return;
    }
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for node in &scene.nodes {
        *name_counts.entry(node.name.as_str()).or_insert(0) += 1;
    }
    // Owned copy so the count lookup does not borrow `scene` across the mutation.
    let unique: HashMap<String, ()> = name_counts
        .iter()
        .filter(|(_, count)| **count == 1)
        .map(|(name, _)| ((*name).to_string(), ()))
        .collect();
    for node in &mut scene.nodes {
        if !unique.contains_key(node.name.as_str()) {
            continue;
        }
        let Some(transform) = node.transform_3d.as_mut() else {
            continue;
        };
        for edit in edits {
            if edit.node != node.name {
                continue;
            }
            match &edit.value {
                TimelineSampleValue::Position(position) => transform.position = *position,
                TimelineSampleValue::Rotation(rotation) => transform.rotation = *rotation,
                TimelineSampleValue::Scale(scale) => transform.scale = *scale,
            }
        }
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

    let importers = importer_registry_for_project(project_dir, active_profile.clone())?;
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
    let candidate = project_dir.join(source_path);
    if !candidate.exists() {
        return Ok(None);
    }
    let canonical = candidate.canonicalize()?;
    if !canonical.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidAssetPath(
            source_path.to_string(),
        ));
    }

    Ok(Some(candidate))
}

fn resolve_ui_stylesheet_source_file(
    project_dir: &Path,
    ui_document_file: &Path,
    asset_id: &str,
    href: &str,
) -> Result<PathBuf, EditorProjectError> {
    let href = href.trim();
    let href_path = Path::new(href);
    let extension = href_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if href.is_empty()
        || href.contains("://")
        || href.contains('?')
        || href.contains('#')
        || !href_path.is_relative()
        || extension.to_ascii_lowercase() != "css"
    {
        return Err(EditorProjectError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        });
    }

    let document_dir = ui_document_file.parent().unwrap_or(project_dir);
    let candidate = document_dir.join(href_path);
    if !candidate.is_file() {
        return Err(EditorProjectError::UiStylesheetNotFound {
            asset: asset_id.to_string(),
            href: href.to_string(),
        });
    }

    let project_root = project_dir.canonicalize()?;
    let canonical = candidate.canonicalize()?;
    if !canonical.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        });
    }
    Ok(candidate)
}

fn ui_style_source_buffers(
    project_dir: &Path,
    ui_document_file: &Path,
    asset_id: &str,
    markup: &str,
) -> Result<Vec<UiStyleSourceBuffer>, EditorProjectError> {
    let mut sources = Vec::new();
    for block in crate::ui_document::embedded_style_blocks(markup) {
        sources.push(UiStyleSourceBuffer {
            kind: crate::ui_document::UiStyleSourceKind::EmbeddedStyle,
            key: format!("style:{}", block.index),
            css: block.css,
            linked_file: None,
            embedded_range: Some(block.content_range),
        });
    }
    for href in crate::ui_document::linked_stylesheet_hrefs(markup)? {
        let stylesheet_file =
            resolve_ui_stylesheet_source_file(project_dir, ui_document_file, asset_id, &href)?;
        let css = std::fs::read_to_string(&stylesheet_file).map_err(|_| {
            EditorProjectError::InvalidUiStylesheetHref {
                asset: asset_id.to_string(),
                href: href.clone(),
            }
        })?;
        sources.push(UiStyleSourceBuffer {
            kind: crate::ui_document::UiStyleSourceKind::LinkedStylesheet,
            key: href,
            css,
            linked_file: Some(stylesheet_file),
            embedded_range: None,
        });
    }
    Ok(sources)
}

fn stylesheet_declaration_field(
    property: &crate::ui_document::UiResolvedStyleProperty,
) -> Result<String, EditorProjectError> {
    let rule = property.rule_index.ok_or_else(|| {
        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(property.property.clone())
    })?;
    let declaration = property.declaration_index.ok_or_else(|| {
        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(property.property.clone())
    })?;
    Ok(format!("decl:{rule}:{declaration}"))
}

fn replace_embedded_style_block(
    markup: &str,
    source: &UiStyleSourceBuffer,
    css: &str,
) -> Result<String, EditorProjectError> {
    let range = source.embedded_range.clone().ok_or_else(|| {
        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(source.key.clone())
    })?;
    let mut next = String::with_capacity(markup.len() - (range.end - range.start) + css.len());
    next.push_str(&markup[..range.start]);
    next.push_str(css);
    next.push_str(&markup[range.end..]);
    Ok(next)
}

fn insert_embedded_style_block(markup: &str, css: &str) -> Result<String, EditorProjectError> {
    let lower = markup.to_ascii_lowercase();
    let Some(head_close) = lower.find("</head>") else {
        return Err(crate::ui_document::UiDocumentError::MissingRoot.into());
    };
    let mut next = String::with_capacity(markup.len() + css.len() + 20);
    next.push_str(&markup[..head_close]);
    if !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str("<style>\n");
    next.push_str(css);
    if !css.ends_with('\n') {
        next.push('\n');
    }
    next.push_str("</style>\n");
    next.push_str(&markup[head_close..]);
    Ok(next)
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
    if normalized != "assets" && !normalized.starts_with("assets/") {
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
    let manifest = ProjectManifest::load(project_dir)?;
    let package_defines = managed_package_defines_for_manifest(&manifest)?;
    scaffold::generate_directory_build_props(project_dir, &paths, &package_defines)?;
    Ok(())
}

fn refresh_directory_build_props(
    project_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    package_defines: &str,
) -> Result<(), EditorProjectError> {
    if let Some(tools) = tools {
        scaffold::generate_directory_build_props(
            project_dir,
            &tools.engine_paths,
            package_defines,
        )?;
        return Ok(());
    }
    if project_dir.join("Directory.Build.props").exists() {
        return Ok(());
    }
    Err(EditorProjectError::EnginePathsUnavailable)
}

fn resolve_engine_paths() -> Option<scaffold::EnginePaths> {
    resolve_editor_dotnet_tools().map(|tools| tools.engine_paths)
}

fn managed_package_defines_for_manifest(
    manifest: &ProjectManifest,
) -> Result<String, EditorProjectError> {
    let packages = manifest.resolve_engine_packages()?;
    Ok(acacia_engine_packages::managed_engine_package_defines(
        &packages,
    ))
}

fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}

fn resolve_editor_dotnet_tools() -> Option<EditorDotnetTools> {
    let workspace_candidates = workspace_dotnet_tool_candidates();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        let mut candidates = vec![PathBuf::from(dir)];
        candidates.extend(workspace_candidates.iter().cloned());
        if let Some(tools) = resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::ExplicitEngineDir,
            &candidates,
        ) {
            return Some(tools);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe
            .parent()
            .and_then(Path::parent)
            .map(|path| path.join("lib/dotnet"))
        {
            if let Some(tools) = resolve_editor_dotnet_tools_from_candidates(
                EditorDotnetToolSource::AppBundle,
                &[dir],
            ) {
                return Some(tools);
            }
        }
    }

    if !workspace_candidates.is_empty() {
        return resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::Workspace,
            &workspace_candidates,
        );
    }

    None
}

fn workspace_dotnet_tool_candidates() -> Vec<PathBuf> {
    let Some(workspace) = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    else {
        return Vec::new();
    };
    vec![
        workspace.join("dotnet/Acacia/Engine/bin/Debug/net10.0"),
        workspace.join("dotnet/Acacia/SourceGenerator/bin/Debug/netstandard2.0"),
        workspace.join("dotnet/Acacia/FieldScanner/bin/Debug/net10.0"),
    ]
}

fn resolve_editor_dotnet_tools_from_candidates(
    source: EditorDotnetToolSource,
    candidates: &[PathBuf],
) -> Option<EditorDotnetTools> {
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

    let field_scanner_dll = candidates
        .iter()
        .map(|candidate| candidate.join("FieldScanner.dll"))
        .find(|path| path.exists());

    Some(EditorDotnetTools {
        engine_paths: scaffold::EnginePaths {
            engine_dll,
            source_generator_dll,
        },
        field_scanner_dll,
        source,
    })
}

/// Rebuild the Acacia source generator from source so the prebuilt analyzer DLL
/// the script build consumes is up to date.
///
/// The editor's `Directory.Build.props` wires the generator in as a *prebuilt*
/// `<Analyzer Include="…/SourceGenerator/bin/Debug/netstandard2.0/Acacia.SourceGenerator.dll" />`
/// (see `acacia_project::scaffold::generate_directory_build_props`). MSBuild
/// treats that path as an opaque input and never builds the generator's csproj,
/// so an engine-side generator edit leaves a stale DLL emitting the old
/// behaviour-manifest schema. `dotnet build -c Debug` of the csproj rebuilds it
/// into exactly that `Debug/netstandard2.0` output the props file points at; the
/// build is incremental (~1s when already current), so running it every time is
/// cheap. Failures surface in the editor console like any other build failure.
///
/// In an installed/packaged editor with no source checkout the generator csproj
/// is absent — there is nothing to rebuild and the shipped DLL is authoritative,
/// so we skip silently (mirroring the NativeAOT builder's behaviour).
fn ensure_source_generator_dll(
    cancel: &BuildCancelHandle,
    working_dir: &Path,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let generator_project =
        workspace.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    if !generator_project.exists() {
        return Ok(());
    }

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&generator_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .current_dir(working_dir)
        .env("PWD", working_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::SourceGeneratorBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Rebuild the editor-facing engine DLL so the scripts-native editor output
/// references an `Acacia.Engine.dll` that contains editor-only reload entry
/// points such as `ReloadBridge`.
fn ensure_editor_engine_dll(
    cancel: &BuildCancelHandle,
    working_dir: &Path,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let engine_project = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !engine_project.exists() {
        return Ok(());
    }

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&engine_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaEditor=true")
        .current_dir(working_dir)
        .env("PWD", working_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::EngineBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    tools: Option<&EditorDotnetTools>,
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

    std::fs::create_dir_all(field_scan_output_dir)?;
    let mut command = Command::new("dotnet");
    if let Some(scanner_dll) = tools.and_then(|tools| tools.field_scanner_dll.as_ref()) {
        command.arg(scanner_dll);
    } else {
        let workspace = workspace_root();
        let scanner_project = workspace.join("dotnet/Acacia/FieldScanner/FieldScanner.csproj");
        if !scanner_project.exists() {
            return Err(EditorProjectError::FieldScannerUnavailable(
                scanner_project.display().to_string(),
            ));
        }
        command
            .arg("run")
            .arg("--project")
            .arg(&scanner_project)
            .arg("--");
    }
    command
        .arg("--assembly")
        .arg(&assembly)
        .arg("--rust-output")
        .arg(field_scan_output_dir)
        .arg("--bin-output")
        .arg(output_dir)
        .current_dir(output_dir)
        .env("PWD", output_dir);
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
        // Match the canonical registry/importer type name for `.acacia` node
        // files ("Node", set by `acacia-import`'s NodeImporter). A never-built
        // node file (no registry `type_name`) falls through to this inference, so
        // both the registered and path-inferred paths now produce the SAME kind
        // string. The instantiate gate and Instantiate menu match exactly one
        // value; the prior "Node File" outlier silently broke those for
        // registered node assets.
        "acacia" => "Node",
        "acacia-material" => "Material",
        "acaciadata" => "Data",
        "html" => "UIDocument",
        "css" => "CSS",
        "cs" => "Script",
        "csproj" => "Script Project",
        "sln" => "Solution",
        _ => "Asset",
    }
}

fn is_ui_document_path(path: &str) -> bool {
    matches!(
        Path::new(path).extension().and_then(|value| value.to_str()),
        Some("html")
    )
}

fn is_css_stylesheet_path(path: &str) -> bool {
    matches!(
        Path::new(path).extension().and_then(|value| value.to_str()),
        Some("css")
    )
}

fn is_node_asset_path(path: &str) -> bool {
    matches!(
        Path::new(path).extension().and_then(|value| value.to_str()),
        Some("acacia")
    )
}

fn parse_bool_field(value: &str) -> Option<bool> {
    match value.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{EditorStateError, ScriptAttachRule};
    use acacia_api_desc::{DescriptorValue, FieldType};
    use acacia_asset::ManifestEntry;
    use acacia_node::{NodeData, NodeHeader, NodeSettings};
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};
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

    fn tiny_gif_bytes() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for color in [Rgba([10, 20, 30, 255]), Rgba([200, 100, 50, 255])] {
                let image = RgbaImage::from_pixel(4, 4, color);
                let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
                encoder.encode_frame(frame).unwrap();
            }
        }
        bytes
    }

    #[test]
    fn open_created_project_populates_world_and_assets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let snapshot = state.snapshot();

        assert_eq!(snapshot.project_name, "sample-project");
        assert_eq!(snapshot.project_path, project_dir.display().to_string());
        assert_eq!(snapshot.nodes.len(), 1);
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

    /// Write a behaviour manifest JSON under a fresh project dir and parse it
    /// through `load_script_behavior_manifest`, returning the loaded entries.
    fn load_behavior_manifest_json(
        json: &str,
    ) -> Result<Vec<ScriptBehaviorEntry>, EditorProjectError> {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().to_path_buf();
        let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::write(scripts_dir.join(BEHAVIOR_MANIFEST_FILE), json).unwrap();
        load_script_behavior_manifest(&project_dir).map(|(behaviors, _status)| behaviors)
    }

    #[test]
    fn behavior_manifest_requires_dimension() {
        let json = r#"{
            "schemaVersion": 1,
            "behaviors": [
                { "fullName": "Game.Stale", "name": "Stale", "typeId": 1, "callbackMask": 0 }
            ]
        }"#;
        assert!(matches!(
            load_behavior_manifest_json(json),
            Err(EditorProjectError::BehaviorManifestInvalid(_))
        ));
    }

    #[test]
    fn behavior_manifest_general_dimension_attaches_anywhere() {
        let json = r#"{
            "schemaVersion": 1,
            "behaviors": [
                {
                    "fullName": "Game.Logic", "name": "Logic", "typeId": 2,
                    "callbackMask": 0, "dimension": "general"
                }
            ]
        }"#;
        let behaviors = load_behavior_manifest_json(json).unwrap();
        assert_eq!(behaviors[0].dimension, ScriptDimension::General);
        assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Anywhere);
    }

    #[test]
    fn behavior_manifest_2d_dimension_requires_2d() {
        let json = r#"{
            "schemaVersion": 1,
            "behaviors": [
                {
                    "fullName": "Game.Mover2D", "name": "Mover2D", "typeId": 3,
                    "callbackMask": 0, "dimension": "2d"
                }
            ]
        }"#;
        let behaviors = load_behavior_manifest_json(json).unwrap();
        assert_eq!(behaviors[0].dimension, ScriptDimension::D2);
        assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Requires2D);
    }

    #[test]
    fn behavior_manifest_3d_dimension_requires_3d() {
        let json = r#"{
            "schemaVersion": 1,
            "behaviors": [
                {
                    "fullName": "Game.Mover3D", "name": "Mover3D", "typeId": 4,
                    "callbackMask": 0, "dimension": "3d"
                }
            ]
        }"#;
        let behaviors = load_behavior_manifest_json(json).unwrap();
        assert_eq!(behaviors[0].dimension, ScriptDimension::D3);
        assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Requires3D);
    }

    #[test]
    fn behavior_manifest_rejects_unknown_dimension_string() {
        let json = r#"{
            "schemaVersion": 1,
            "behaviors": [
                {
                    "fullName": "Game.Weird", "name": "Weird", "typeId": 5,
                    "callbackMask": 0, "dimension": "unknown"
                }
            ]
        }"#;
        assert!(matches!(
            load_behavior_manifest_json(json),
            Err(EditorProjectError::BehaviorManifestInvalid(_))
        ));
    }

    #[test]
    fn behavior_manifest_rejects_unsupported_schema_version() {
        let json = r#"{
            "schemaVersion": 99,
            "behaviors": [
                {
                    "fullName": "Game.Unsupported", "name": "Unsupported", "typeId": 6,
                    "callbackMask": 0, "dimension": "3d"
                }
            ]
        }"#;
        assert!(matches!(
            load_behavior_manifest_json(json),
            Err(EditorProjectError::BehaviorManifestInvalid(_))
        ));
    }

    #[test]
    fn behavior_manifest_rejects_subzero_schema_version() {
        let json = r#"{
            "schemaVersion": 0,
            "behaviors": [
                { "fullName": "Game.Old", "name": "Old", "typeId": 7, "callbackMask": 0 }
            ]
        }"#;
        assert!(matches!(
            load_behavior_manifest_json(json),
            Err(EditorProjectError::BehaviorManifestInvalid(_))
        ));
    }

    #[test]
    fn parses_script_field_descriptors_keyed_by_full_name() {
        // A descriptor manifest as `FieldScanner` writes it: one `script://`-keyed
        // entry per script, carrying typed fields with defaults; engine component
        // descriptors (non-`script://` keys) are ignored.
        let json = r#"{
            "schemaVersion": 1,
            "components": [
                {
                    "id": "00000000-0000-0000-0000-000000000001",
                    "key": "script://GameAssembly/Game.Mover",
                    "name": "Mover",
                    "displayName": "Mover",
                    "category": "scripting",
                    "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                    "fields": [
                        {"name": "speed", "displayName": "Speed", "ty": {"kind": "f32"}, "defaultValue": 3.5, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                        {"name": "mode", "displayName": "Mode", "ty": {"kind": "enum", "variants": ["Idle", "Run"]}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                    ]
                },
                {
                    "id": "00000000-0000-0000-0000-000000000002",
                    "key": "acacia.core.Transform3D",
                    "name": "Transform3D",
                    "displayName": "Transform3D",
                    "category": "core",
                    "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                    "fields": []
                }
            ]
        }"#;
        let by_name = parse_script_field_descriptors(json);
        assert_eq!(by_name.len(), 1, "only the script:// entry is harvested");
        let fields = by_name.get("Game.Mover").expect("Game.Mover fields");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name, "speed");
        assert_eq!(fields[0].ty, FieldType::F32);
        assert_eq!(fields[0].default_value, Some(DescriptorValue::new(3.5_f64)));
        assert_eq!(
            fields[1].ty,
            FieldType::Enum {
                variants: vec!["Idle".to_string(), "Run".to_string()]
            }
        );
    }

    #[test]
    fn parse_script_field_descriptors_skips_undecodable_field_keeps_rest() {
        // A future field-type kind the editor cannot decode must drop only that
        // field, not the whole script (forward compatibility without a schema bump).
        let json = r#"{
            "schemaVersion": 1,
            "components": [{
                "id": "00000000-0000-0000-0000-000000000001",
                "key": "script://GameAssembly/Game.Mover",
                "name": "Mover", "displayName": "Mover", "category": "scripting",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": [
                    {"name": "ok", "displayName": "Ok", "ty": {"kind": "i32"}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "future", "displayName": "Future", "ty": {"kind": "hypercube"}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                ]
            }]
        }"#;
        let by_name = parse_script_field_descriptors(json);
        let fields = by_name.get("Game.Mover").expect("Game.Mover fields");
        assert_eq!(fields.len(), 1, "undecodable field is skipped");
        assert_eq!(fields[0].name, "ok");
    }

    #[test]
    fn parse_script_field_descriptors_tolerates_malformed_manifest() {
        assert!(parse_script_field_descriptors("not json").is_empty());
        assert!(parse_script_field_descriptors("{}").is_empty());
    }

    #[test]
    fn load_script_behavior_manifest_attaches_descriptor_fields_by_full_name() {
        // End to end: both manifests present in the scripts-native dir. The loaded
        // behaviour entry carries the descriptor fields matched by full name.
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().to_path_buf();
        let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::write(
            scripts_dir.join(BEHAVIOR_MANIFEST_FILE),
            r#"{"schemaVersion": 1, "behaviors": [
                {"fullName": "Game.Mover", "name": "Mover", "typeId": 1, "callbackMask": 0, "dimension": "general"}
            ]}"#,
        )
        .unwrap();
        std::fs::write(
            scripts_dir.join(DESCRIPTOR_MANIFEST_FILE),
            r#"{"schemaVersion": 1, "components": [{
                "id": "00000000-0000-0000-0000-000000000001",
                "key": "script://GameAssembly/Game.Mover",
                "name": "Mover", "displayName": "Mover", "category": "scripting",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": [
                    {"name": "speed", "displayName": "Speed", "ty": {"kind": "f32"}, "defaultValue": 1.0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                ]
            }]}"#,
        )
        .unwrap();

        let (behaviors, status) = load_script_behavior_manifest(&project_dir).unwrap();
        assert_eq!(status, DescriptorManifestStatus::Loaded);
        assert_eq!(behaviors.len(), 1);
        assert_eq!(behaviors[0].fields.len(), 1);
        assert_eq!(behaviors[0].fields[0].name, "speed");
    }

    #[test]
    fn load_script_behavior_manifest_without_descriptor_manifest_leaves_fields_empty() {
        // A behaviour manifest with no sibling descriptor manifest still loads:
        // every script simply has no inspector fields.
        let behaviors = load_behavior_manifest_json(
            r#"{"schemaVersion": 1, "behaviors": [
                {"fullName": "Game.Mover", "name": "Mover", "typeId": 1, "callbackMask": 0, "dimension": "general"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(behaviors.len(), 1);
        assert!(behaviors[0].fields.is_empty());
    }

    #[test]
    fn load_script_field_descriptors_reports_absent_when_no_manifest() {
        // No descriptor_manifest.json next to the behaviour manifest: the load is
        // tolerant (empty map) but the status records *why* so the caller can warn.
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().to_path_buf();
        std::fs::create_dir_all(project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR)).unwrap();
        let (fields, status) = load_script_field_descriptors(&project_dir);
        assert!(fields.is_empty());
        assert_eq!(status, DescriptorManifestStatus::Absent);
    }

    #[test]
    fn load_script_field_descriptors_reports_broken_when_manifest_unparseable() {
        // An unparseable descriptor manifest must surface as Broken (not silently
        // empty), naming the path so the user can act.
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().to_path_buf();
        let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::write(
            scripts_dir.join(DESCRIPTOR_MANIFEST_FILE),
            "{ this is not valid json",
        )
        .unwrap();
        let (fields, status) = load_script_field_descriptors(&project_dir);
        assert!(fields.is_empty());
        assert!(matches!(status, DescriptorManifestStatus::Broken(_)));
    }

    #[test]
    fn descriptor_status_console_is_silent_when_loaded() {
        assert!(descriptor_status_console(&DescriptorManifestStatus::Loaded, true).is_none());
    }

    #[test]
    fn descriptor_status_console_absent_is_silent_without_behaviours() {
        // A never-built project (no behaviours) has nothing to warn about yet.
        assert!(descriptor_status_console(&DescriptorManifestStatus::Absent, false).is_none());
    }

    #[test]
    fn descriptor_status_console_absent_warns_with_behaviours() {
        // Behaviours but no descriptors = stale/partial build -> Warn + remedy.
        let (level, message) =
            descriptor_status_console(&DescriptorManifestStatus::Absent, true).unwrap();
        assert_eq!(level, ConsoleLevel::Warn);
        assert!(message.contains("Build Scripts"));
        assert!(message.contains("descriptor_manifest.json"));
    }

    #[test]
    fn descriptor_status_console_broken_errors_naming_path() {
        let path = PathBuf::from("/proj/scripts-native/descriptor_manifest.json");
        let (level, message) =
            descriptor_status_console(&DescriptorManifestStatus::Broken(path.clone()), true)
                .unwrap();
        assert_eq!(level, ConsoleLevel::Error);
        assert!(message.contains(&path.display().to_string()));
        assert!(message.contains("Build Scripts"));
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
    fn open_rejects_startup_world_outside_project() {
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

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build]
startup_world = "../outside.acacia"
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
    fn open_rejects_startup_world_symlink_outside_project() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        scaffold::create_project(
            &project_dir,
            "sample-project",
            scaffold::ScaffoldOptions::default(),
        )
        .unwrap();
        let outside_world = temp.path().join("outside.acacia");
        std::fs::write(&outside_world, "outside").unwrap();
        std::os::unix::fs::symlink(
            &outside_world,
            project_dir.join("assets/worlds/outside-link.acacia"),
        )
        .unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"[project]
name = "sample-project"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build]
startup_world = "assets/worlds/outside-link.acacia"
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
    fn save_project_world_persists_node_edits() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let root_id = state.snapshot().nodes[0].id.clone();
        state.select_node(&root_id);
        state.rename_selected_node("Player").unwrap();
        save_project_world_from_state(&state).unwrap();

        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();

        assert_eq!(reopened.snapshot().nodes[0].name, "Player");
    }

    #[test]
    fn save_project_world_rejects_missing_roots() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        state.set_nodes(vec![]);
        let result = save_project_world_from_state(&state);

        assert!(matches!(
            result,
            Err(EditorProjectError::State(
                EditorStateError::InvalidRootCount(0)
            ))
        ));
    }

    #[test]
    fn save_project_world_rejects_escaped_world_document_path() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: "Escaped World".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        };
        state.set_world_document("../outside.acacia", &header);
        let result = save_project_world_from_state(&state);

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidProjectRelativePath(_))
        ));
        assert!(!temp.path().join("outside.acacia").exists());
    }

    #[cfg(unix)]
    #[test]
    fn save_project_world_rejects_symlink_world_document_path() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let outside_world = temp.path().join("outside.acacia");
        std::fs::write(&outside_world, "outside").unwrap();
        std::os::unix::fs::symlink(
            &outside_world,
            project_dir.join("assets/worlds/outside-link.acacia"),
        )
        .unwrap();
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: "Escaped World".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        };
        state.set_world_document("assets/worlds/outside-link.acacia", &header);
        let result = save_project_world_from_state(&state);

        assert!(matches!(
            result,
            Err(EditorProjectError::InvalidProjectRelativePath(_))
        ));
        assert_eq!(std::fs::read_to_string(outside_world).unwrap(), "outside");
    }

    #[test]
    fn register_refresh_and_delete_project_asset_update_registry() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        let registered = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
            .unwrap();

        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();
        assert!(reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.node_asset"));

        delete_project_asset(&mut reopened, &registered.id).unwrap();
        refresh_project_assets(&mut reopened).unwrap();

        assert!(!reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.node_asset"));
    }

    #[test]
    fn refresh_project_assets_registers_node_sources_with_canonical_type() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
        std::fs::write(
            project_dir.join("assets/node-assets/card.acacia"),
            "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Card\"\nformat_version = 1\n",
        )
        .unwrap();

        refresh_project_assets(&mut state).unwrap();

        let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
        let entry = registry
            .lookup_by_path("assets/node-assets/card.acacia")
            .expect("Node asset is registered");
        assert_eq!(entry.type_name.as_deref(), Some("Node"));
        let asset = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == "assets/node-assets/card.acacia")
            .expect("Node asset appears in the browser");
        assert_eq!(asset.kind, "Node");
    }

    #[test]
    fn refresh_project_assets_normalizes_untyped_node_source_entry() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
        std::fs::write(
            project_dir.join("assets/node-assets/card.acacia"),
            "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Card\"\nformat_version = 1\n",
        )
        .unwrap();
        let mut registry = AssetRegistry::new();
        registry.register("assets/node-assets/card.acacia");
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();

        refresh_project_assets(&mut state).unwrap();

        let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
        let entry = registry
            .lookup_by_path("assets/node-assets/card.acacia")
            .expect("Node asset remains registered");
        assert_eq!(entry.type_name.as_deref(), Some("Node"));
    }

    #[test]
    fn refresh_project_assets_normalizes_node_source_entry_matched_by_key() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
        std::fs::write(
            project_dir.join("assets/worlds/main.acacia"),
            "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Main\"\nformat_version = 1\n",
        )
        .unwrap();
        let asset_id = AssetId::new();
        let registry = registry_from_entries(vec![RegistryEntry {
            id: asset_id,
            path: "worlds/main.acacia".to_string(),
            key: AssetKey::project("assets/worlds/main.acacia").ok(),
            type_name: Some("UIDocument".to_string()),
            labels: Vec::new(),
            file_id: None,
        }])
        .unwrap();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();

        refresh_project_assets(&mut state).unwrap();

        let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
        let entry = registry
            .lookup_by_path("assets/worlds/main.acacia")
            .expect("existing unprefixed path is canonicalized");
        assert_eq!(entry.id, asset_id);
        assert_eq!(entry.type_name.as_deref(), Some("Node"));
        assert!(registry.lookup_by_path("worlds/main.acacia").is_none());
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
        register_project_asset(&mut state, ".//assets/foo.png").unwrap();
        register_project_asset(&mut state, ".///assets/bar.png").unwrap();
        let snapshot = state.snapshot();

        assert!(snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/foo.png"));
        assert!(snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/bar.png"));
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
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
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
        register_project_asset(&mut state, ".//assets/custom/player.node_asset").unwrap();
        let asset = get_project_asset_by_path(&state, "assets/custom/player.node_asset")
            .unwrap()
            .unwrap();

        assert_eq!(asset.path, "assets/custom/player.node_asset");
        assert_eq!(asset.name, "player.node_asset");
    }

    #[test]
    fn project_assets_report_import_lifecycle_state() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        let asset_path = project_dir.join("assets/custom/player.txt");
        std::fs::write(&asset_path, "node_asset-v1").unwrap();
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
            output_hash: "cached-node_asset-v1".to_string(),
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

        std::fs::write(&asset_path, "node_asset-changed").unwrap();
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
        std::fs::write(&asset_path, "node_asset-v1").unwrap();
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
    fn project_assets_reject_unprefixed_paths() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::write(project_dir.join("assets/player.node_asset"), "node_asset").unwrap();

        assert!(matches!(
            register_project_asset(&mut state, "player.node_asset"),
            Err(EditorProjectError::InvalidAssetPath(_))
        ));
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
        std::fs::write(
            project_dir.join("assets/custom/player.node_asset"),
            "node_asset",
        )
        .unwrap();
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
            .unwrap()
            .id
            .clone();

        move_project_asset(&mut state, &asset_id, "assets/custom/enemy.node_asset").unwrap();

        assert!(!project_dir.join("assets/custom/player.node_asset").exists());
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/custom/enemy.node_asset")).unwrap(),
            "node_asset"
        );
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/enemy.node_asset"));

        let mut reopened = EditorState::default();
        open_project_into_state(&mut reopened, &project_dir).unwrap();
        assert!(reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/enemy.node_asset"));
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
        std::fs::write(
            project_dir.join("assets/custom/player.node_asset"),
            "node_asset",
        )
        .unwrap();
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
            .unwrap()
            .id
            .clone();

        move_project_asset(&mut state, &asset_id, "assets/new-folder/enemy.node_asset").unwrap();

        assert!(!project_dir.join("assets/custom/player.node_asset").exists());
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/new-folder/enemy.node_asset"))
                .unwrap(),
            "node_asset"
        );
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/new-folder/enemy.node_asset"));
    }

    #[test]
    fn move_project_asset_rejects_duplicate_target() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(
            project_dir.join("assets/custom/player.node_asset"),
            "player",
        )
        .unwrap();
        std::fs::write(project_dir.join("assets/custom/enemy.node_asset"), "enemy").unwrap();
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        register_project_asset(&mut state, "assets/custom/enemy.node_asset").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
            .unwrap()
            .id
            .clone();

        let result = move_project_asset(&mut state, &asset_id, "assets/custom/enemy.node_asset");

        assert!(matches!(
            result,
            Err(EditorProjectError::AssetPathExists(_))
        ));
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/custom/player.node_asset")).unwrap(),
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
        std::fs::write(
            project_dir.join("assets/custom/player.node_asset"),
            "node_asset",
        )
        .unwrap();
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
            .unwrap()
            .id
            .clone();

        rename_project_asset(&mut state, &asset_id, "hero.node_asset").unwrap();

        assert!(project_dir.join("assets/custom/hero.node_asset").exists());
        assert!(state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/hero.node_asset"));
    }

    #[test]
    fn delete_project_asset_removes_file_when_present() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();

        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        std::fs::write(
            project_dir.join("assets/custom/player.node_asset"),
            "node_asset",
        )
        .unwrap();
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
            .unwrap()
            .id
            .clone();

        delete_project_asset(&mut state, &asset_id).unwrap();

        assert!(!project_dir.join("assets/custom/player.node_asset").exists());
        assert!(
            get_project_asset_by_path(&state, "assets/custom/player.node_asset")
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
        let albedo_texture = material_rows
            .iter()
            .find(|field| field.field_key == "albedo_texture")
            .unwrap();
        assert_eq!(albedo_texture.editor_kind, "asset");
        assert_eq!(albedo_texture.asset_type.as_deref(), Some("Texture"));
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn create_timeline_asset_exposes_timeline_inspector_section() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = create_timeline_asset(&mut state, "Opening", 8.5).unwrap();
        assert_eq!(relative_path, "assets/timelines/Opening.acaciadata");
        let source = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
        assert!(source.contains("type = \"Timeline\""));
        assert!(source.contains("duration = 8.5"));

        let asset = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == relative_path)
            .unwrap();
        assert_eq!(asset.kind, "Timeline");
        let rows = asset
            .inspector_fields
            .iter()
            .filter(|field| field.group == "Timeline")
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 6);
        let duration = rows
            .iter()
            .find(|field| field.field_key == "duration")
            .unwrap();
        assert!(duration.editable);
        assert_eq!(duration.value, "8.5");
    }

    #[test]
    fn animation_clip2d_asset_exposes_engine_clip_section_not_data_hint() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let asset_path = project_dir.join("assets/sprites/idle.acaciadata");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(
            &asset_path,
            "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"idle\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\
             direction = \"forward\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle1\"\n\
             duration = 0.25\n",
        )
        .unwrap();

        let clip_rows =
            animation_clip_inspector_fields(&project_dir, "assets/sprites/idle.acaciadata");
        assert_eq!(
            clip_rows
                .iter()
                .find(|field| field.name == "Status")
                .unwrap()
                .value,
            "Sprite clip"
        );
        assert_eq!(
            clip_rows
                .iter()
                .find(|field| field.name == "Frames")
                .unwrap()
                .value,
            "2"
        );
        assert_eq!(
            clip_rows
                .iter()
                .find(|field| field.name == "Duration")
                .unwrap()
                .value,
            "0.375 s"
        );
        assert!(clip_rows.iter().any(|field| {
            field.name == "Frame 1"
                && field.value == "assets/sprites/hero.png#sprite/idle1 (0.25 s)"
        }));

        let data_rows = data_inspector_fields(
            &project_dir,
            "assets/sprites/idle.acaciadata",
            &DataAssetManifest::default(),
        );
        assert!(
            data_rows.is_empty(),
            "engine clip types must not show the generic Build Scripts data hint"
        );
    }

    #[test]
    fn animation_clip3d_asset_exposes_engine_clip_section() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let asset_path = project_dir.join("assets/animations/idle.acaciadata");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(
            &asset_path,
            "type = \"AnimationClip3D\"\n\
             schema = \"acacia.animation_clip_3d.v1\"\n\
             duration = 2.5\n\
             sample_rate = 24.0\n\
             loop_mode = \"Once\"\n",
        )
        .unwrap();

        let rows =
            animation_clip_inspector_fields(&project_dir, "assets/animations/idle.acaciadata");
        assert_eq!(
            rows.iter()
                .find(|field| field.name == "Status")
                .unwrap()
                .value,
            "Editable animation clip"
        );
        assert_eq!(
            rows.iter()
                .find(|field| field.name == "Duration")
                .unwrap()
                .value,
            "2.5 s"
        );
        assert_eq!(
            rows.iter()
                .find(|field| field.name == "Sample Rate")
                .unwrap()
                .value,
            "24 Hz"
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn set_timeline_duration_rewrites_timeline_file() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let relative_path = create_timeline_asset(&mut state, "Opening", 2.0).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == relative_path)
            .unwrap()
            .id
            .clone();

        set_project_asset_field_journaled(&mut state, &asset_id, "duration", "12.25").unwrap();

        let source = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
        assert!(source.contains("duration = 12.25"));
        let asset = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.id == asset_id)
            .unwrap();
        let duration = asset
            .inspector_fields
            .iter()
            .find(|field| field.group == "Timeline" && field.field_key == "duration")
            .unwrap();
        assert_eq!(duration.value, "12.25");
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn selected_timeline_view_parses_tracks_and_clips() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        // No asset selected -> the Timeline panel shows its empty state.
        assert!(selected_timeline_view(&state).is_none());

        // Author a timeline `.acaciadata` with one muted track carrying two clips,
        // then import and select it.
        let relative_path = "assets/timelines/Shot.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"Timeline\"\n\
             duration = 4.0\n\n\
             [[tracks]]\n\
             id = \"t0\"\n\
             name = \"Hero Move\"\n\
             type = \"TransformPosition\"\n\
             binding = \"Hero\"\n\
             muted = true\n\n\
             [[tracks.clips]]\n\
             id = \"c0\"\n\
             start = 0.5\n\
             duration = 1.5\n\n\
             [[tracks.clips]]\n\
             id = \"c1\"\n\
             start = 2.0\n\
             duration = 1.0\n",
        )
        .unwrap();
        let asset_id = import_project_asset(&mut state, relative_path, false).unwrap();
        state.select_asset(&asset_id.to_string());

        let view = selected_timeline_view(&state).expect("selected timeline view");
        assert_eq!(view.asset_name, "Shot.acaciadata");
        assert_eq!(view.context_label, "Timeline Asset");
        assert!(view.editable);
        assert_eq!(view.duration, 4.0);
        assert_eq!(view.tracks.len(), 1);
        assert_eq!(view.tracks[0].id, "t0");
        assert_eq!(view.tracks[0].name, "Hero Move");
        assert_eq!(view.tracks[0].type_name, "TransformPosition");
        assert_eq!(view.tracks[0].binding, "Hero");
        assert_eq!(view.tracks[0].binding_label, "Bound: Hero");
        assert!(view.tracks[0].muted);
        assert!(!view.tracks[0].locked);
        assert_eq!(view.tracks[0].clip_count, 2);
        assert_eq!(view.clips.len(), 2);
        assert_eq!(view.clips[0].id, "c0");
        assert_eq!(view.clips[0].track_id, "t0");
        assert_eq!(view.clips[0].start, 0.5);
        assert_eq!(view.clips[0].duration, 1.5);
        assert_eq!(view.clips[1].id, "c1");
        assert_eq!(view.clips[1].start, 2.0);
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn selected_timeline_view_ignores_animation_clip3d() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = create_animation_clip_asset(&mut state, "Idle", 2.5, 24.0).unwrap();
        let asset_id = get_project_asset_by_path(&state, &relative_path)
            .expect("asset lookup succeeds")
            .expect("registered animation clip asset")
            .id;
        state.select_asset(&asset_id);

        assert!(
            selected_timeline_view(&state).is_none(),
            "animation clips must not open as fake Timeline sequences"
        );
    }

    #[test]
    fn selected_animation_view_opens_empty_animation_clip3d() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = create_animation_clip_asset(&mut state, "Idle", 2.5, 24.0).unwrap();
        let asset_id = get_project_asset_by_path(&state, &relative_path)
            .expect("asset lookup succeeds")
            .expect("registered animation clip asset")
            .id;
        state.select_asset(&asset_id);

        let view = selected_animation_view(&state).expect("animation clip view");
        assert_eq!(view.asset_name, "Idle.acaciadata");
        assert_eq!(view.context_label, "Animation Clip3D");
        assert!(view.editable);
        assert_eq!(view.duration, 2.5);
        assert!(view.status_label.contains("0 bone tracks"));
        assert_eq!(view.sample_rate, 24.0);
        assert_eq!(view.clip_kind, "AnimationClip3D");
        assert_eq!(view.lanes.len(), 2);
        assert_eq!(view.lanes[0].group, "Skeleton");
        assert_eq!(view.lanes[0].name, "Bone Tracks");
        assert!(view.lanes[0].keys.is_empty());
        assert_eq!(view.lanes[1].group, "Curves");
    }

    #[test]
    fn selected_animation_view_opens_animation_clip3d_curve_keys() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/animations/Move.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip3D\"\n\
             schema = \"acacia.animation_clip_3d.v1\"\n\
             duration = 1.0\n\
             sample_rate = 30.0\n\
             loop_mode = \"Loop\"\n\n\
             [[tracks]]\n\
             bone_index = 0\n\n\
             [tracks.translations]\n\
             interpolation = \"Linear\"\n\n\
             [[tracks.translations.keyframes]]\n\
             time = 0.0\n\
             value = [0.0, 0.0, 0.0]\n\n\
             [[tracks.translations.keyframes]]\n\
             time = 1.0\n\
             value = [2.0, 0.0, 0.0]\n\n\
             [tracks.rotations]\n\
             interpolation = \"Linear\"\n\n\
             [[tracks.rotations.keyframes]]\n\
             time = 0.0\n\
             value = [0.0, 0.0, 0.0, 1.0]\n\n\
             [[tracks.rotations.keyframes]]\n\
             time = 1.0\n\
             value = [0.0, 0.0, 0.7071068, 0.7071068]\n\n\
             [tracks.scales]\n\
             interpolation = \"Step\"\n\n\
             [[tracks.scales.keyframes]]\n\
             time = 0.0\n\
             value = [1.0, 1.0, 1.0]\n\n\
             [[tracks.scales.keyframes]]\n\
             time = 1.0\n\
             value = [1.5, 1.5, 1.5]\n\n\
             [[morph_tracks]]\n\
             target_name = \"Smile\"\n\n\
             [morph_tracks.weights]\n\
             interpolation = \"Linear\"\n\n\
             [[morph_tracks.weights.keyframes]]\n\
             time = 0.0\n\
             value = 0.0\n\n\
             [[morph_tracks.weights.keyframes]]\n\
             time = 1.0\n\
             value = 1.0\n",
        )
        .unwrap();
        let asset_id = import_project_asset(&mut state, relative_path, false).unwrap();
        state.select_asset(&asset_id.to_string());

        let view = selected_animation_view(&state).expect("animation clip view");
        assert_eq!(view.context_label, "Animation Clip3D");
        assert!(view.editable);
        assert_eq!(view.lanes.len(), 4);
        assert_eq!(view.lanes[0].group, "Bone 0");
        assert_eq!(view.lanes[0].name, "Translation");
        assert_eq!(view.lanes[0].value_kind, "Vec3Curve");
        assert_eq!(view.lanes[0].summary, "2 keys");
        assert_eq!(view.lanes[0].keys[1].time, 1.0);
        assert_eq!(view.lanes[0].keys[1].value, "[2, 0, 0]");
        assert_eq!(view.lanes[3].group, "Morph Targets");
        assert_eq!(view.lanes[3].name, "Smile");
        assert_eq!(view.lanes[3].keys[1].value, "1");
        assert!(view.status_label.contains("8 keys"));
    }

    #[test]
    fn selected_animation_view_opens_animation_clip2d_frames() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/sprites/idle.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"idle\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\
             direction = \"forward\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle1\"\n\
             duration = 0.25\n",
        )
        .unwrap();
        state.set_assets(vec![AssetEntry::new(
            "idle-clip",
            "idle.acaciadata",
            "AnimationClip2D",
            "assets/sprites/idle.acaciadata",
        )
        .with_data_type_name("AnimationClip2D")]);
        state.select_asset("idle-clip");

        let view = selected_animation_view(&state).expect("animation clip view");
        assert_eq!(view.asset_name, "idle.acaciadata");
        assert_eq!(view.context_label, "Animation Clip2D");
        assert!(view.editable);
        assert_eq!(view.duration, 0.375);
        assert_eq!(view.frame_duration, 0.125);
        assert_eq!(view.loop_mode, "Loop");
        assert_eq!(view.direction, "forward");
        assert_eq!(view.clip_kind, "AnimationClip2D");
        assert_eq!(view.lanes.len(), 1);
        assert_eq!(view.lanes[0].group, "SpriteRenderer2D");
        assert_eq!(view.lanes[0].name, "Sprite");
        assert_eq!(view.lanes[0].keys.len(), 2);
        assert_eq!(
            view.lanes[0].keys[0].source,
            "assets/sprites/hero.png#sprite/idle0"
        );
        assert_eq!(view.lanes[0].keys[0].value, "idle0");
        assert_eq!(view.lanes[0].keys[0].time, 0.0);
        assert_eq!(view.lanes[0].keys[1].time, 0.125);
        assert_eq!(view.lanes[0].keys[1].duration, 0.25);
    }

    #[test]
    fn animation_clip2d_sample_rate_edit_rewrites_frame_duration() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/sprites/idle.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"idle\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle1\"\n",
        )
        .unwrap();
        let mut registry = AssetRegistry::new();
        let asset_id = registry
            .register_with_type(relative_path, ANIMATION_CLIP_2D_DATA_TYPE)
            .to_string();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
        state.set_assets(load_asset_registry(&project_dir).unwrap());
        state.select_asset(&asset_id);

        let operation =
            animation_clip2d_set_sample_rate(&mut state, &asset_id, "10").expect("edit clip fps");

        assert!(operation.has_effect());
        let text = std::fs::read_to_string(&source).unwrap();
        assert!(text.contains("frame_duration = 0.1"));
        let view = selected_animation_view(&state).expect("animation view after edit");
        assert_eq!(view.sample_rate, 10.0);
        assert_eq!(view.lanes[0].keys[1].time, 0.1);
    }

    #[test]
    fn animation_clip3d_sample_rate_edit_rewrites_sample_rate() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = create_animation_clip_asset(&mut state, "Idle", 2.5, 24.0).unwrap();
        let asset_id = get_project_asset_by_path(&state, &relative_path)
            .expect("asset lookup succeeds")
            .expect("registered animation clip asset")
            .id;
        state.select_asset(&asset_id);

        let operation =
            animation_clip3d_set_sample_rate(&mut state, &asset_id, "60").expect("edit clip hz");

        assert!(operation.has_effect());
        let text = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
        assert!(text.contains("sample_rate = 60.0"));
        let view = selected_animation_view(&state).expect("animation view after edit");
        assert_eq!(view.sample_rate, 60.0);
    }

    #[test]
    fn animation_clip3d_sample_rate_edit_rolls_back_when_reimport_fails() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/animations/broken.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip3D\"\n\
             schema = \"acacia.animation_clip_3d.v1\"\n\
             duration = 1.0\n\
             sample_rate = 24.0\n\
             loop_mode = \"Loop\"\n\n\
             [[tracks]]\n\
             bone_index = 0\n\n\
             [tracks.translations]\n\
             interpolation = \"Linear\"\n\n\
             [[tracks.translations.keyframes]]\n\
             time = 0.0\n\
             value = [0.0, 0.0, 0.0]\n",
        )
        .unwrap();
        let mut registry = AssetRegistry::new();
        let asset_id = registry
            .register_with_type(relative_path, ANIMATION_CLIP_3D_DATA_TYPE)
            .to_string();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
        state.set_assets(load_asset_registry(&project_dir).unwrap());

        let err = animation_clip3d_set_sample_rate(&mut state, &asset_id, "60").unwrap_err();

        assert!(matches!(err, EditorProjectError::AssetRegistry(_)));
        let text = std::fs::read_to_string(&source).unwrap();
        assert!(text.contains("sample_rate = 24.0"));
        assert!(!text.contains("sample_rate = 60.0"));
    }

    #[test]
    fn animation_clip2d_key_duration_edit_rewrites_frame_table() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/sprites/idle.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"idle\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle1\"\n",
        )
        .unwrap();
        let mut registry = AssetRegistry::new();
        let asset_id = registry
            .register_with_type(relative_path, ANIMATION_CLIP_2D_DATA_TYPE)
            .to_string();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
        state.set_assets(load_asset_registry(&project_dir).unwrap());
        state.select_asset(&asset_id);

        let operation = animation_clip2d_set_key_duration(&mut state, &asset_id, 1, "0.25")
            .expect("edit key duration");

        assert!(operation.has_effect());
        let text = std::fs::read_to_string(&source).unwrap();
        assert!(text.contains("duration = 0.25"));
        let view = selected_animation_view(&state).expect("animation view after edit");
        assert_eq!(view.lanes[0].keys[1].duration, 0.25);
        assert_eq!(view.duration, 0.375);
    }

    #[test]
    fn animation_clip2d_timing_edits_reject_invalid_values() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/sprites/idle.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"idle\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/hero.png#sprite/idle0\"\n",
        )
        .unwrap();
        let mut registry = AssetRegistry::new();
        let asset_id = registry
            .register_with_type(relative_path, ANIMATION_CLIP_2D_DATA_TYPE)
            .to_string();
        write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
        state.set_assets(load_asset_registry(&project_dir).unwrap());

        let fps_err = animation_clip2d_set_sample_rate(&mut state, &asset_id, "0").unwrap_err();
        assert!(matches!(
            fps_err,
            EditorProjectError::InvalidAnimationClipEdit(_)
        ));
        let key_err =
            animation_clip2d_set_key_duration(&mut state, &asset_id, 4, "0.1").unwrap_err();
        assert!(matches!(
            key_err,
            EditorProjectError::InvalidAnimationClipEdit(_)
        ));
        let duration_err =
            animation_clip2d_set_key_duration(&mut state, &asset_id, 0, "-1").unwrap_err();
        assert!(matches!(
            duration_err,
            EditorProjectError::InvalidAnimationClipEdit(_)
        ));
    }

    #[test]
    fn selected_animation_view_opens_animator2d_bound_clip_from_node_selection() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/sprites/goblin__idle_down.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"goblin_idle_down\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\
             direction = \"forward\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/goblin.png#sprite/idle_down_0\"\n\n\
             [[frames]]\n\
             sprite = \"assets/sprites/goblin.png#sprite/idle_down_1\"\n",
        )
        .unwrap();
        state.set_assets(vec![AssetEntry::new(
            "idle-clip",
            "goblin__idle_down.acaciadata",
            "AnimationClip2D",
            "assets/sprites/goblin__idle_down.acaciadata",
        )
        .with_data_type_name("AnimationClip2D")]);

        let mut animator = toml::Table::new();
        animator.insert(
            "Clip".to_string(),
            toml::Value::String("idle-clip".to_string()),
        );
        let mut node = Node::new_with_dimension("goblin-node", "goblin_24153", NodeDimension::D2);
        node.components
            .insert("Animator2D".to_string(), toml::Value::Table(animator));
        state.set_nodes(vec![node]);
        state.select_node("goblin-node");

        let view = selected_animation_view(&state).expect("node-bound animation view");
        assert_eq!(view.asset_id, "idle-clip");
        assert_eq!(view.asset_name, "goblin__idle_down.acaciadata");
        assert_eq!(view.context_label, "Animator2D: goblin_24153");
        assert_eq!(view.status_label, "Node-bound sprite clip · 2 keys");
        assert!(!view.editable);
        assert_eq!(view.lanes.len(), 1);
        assert_eq!(view.lanes[0].name, "Sprite");
        assert_eq!(view.lanes[0].keys.len(), 2);
        assert_eq!(
            view.lanes[0].keys[0].source,
            "assets/sprites/goblin.png#sprite/idle_down_0"
        );
        assert_eq!(view.lanes[0].keys[0].value, "idle_down_0");
    }

    #[test]
    fn selected_animation_view_reports_missing_animator2d_clip_asset() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let mut animator = toml::Table::new();
        animator.insert(
            "Clip".to_string(),
            toml::Value::String("missing-clip".to_string()),
        );
        let mut node = Node::new_with_dimension("goblin-node", "goblin_24153", NodeDimension::D2);
        node.components
            .insert("Animator2D".to_string(), toml::Value::Table(animator));
        state.set_nodes(vec![node]);
        state.select_node("goblin-node");

        let view = selected_animation_view(&state).expect("missing clip view");
        assert_eq!(view.asset_id, "missing-clip");
        assert_eq!(view.asset_name, "goblin_24153");
        assert_eq!(view.context_label, "Animator2D");
        assert!(view
            .status_label
            .contains("Animator2D clip asset not found: missing-clip"));
        assert!(view.lanes.is_empty());
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn parse_timeline_tracks_clip_count_matches_surfaced_clips() {
        // A hand-edited document may put non-table junk into a `clips` array. The
        // per-track badge must count only the clips actually surfaced, so the
        // gutter count never disagrees with the clip list or inspector total.
        let table = "duration = 1.0\n\
             [[tracks]]\n\
             id = \"t0\"\n\
             clips = [ { id = \"c0\", start = 0.0, duration = 0.5 }, 7, \"junk\" ]\n"
            .parse::<toml::Table>()
            .unwrap();

        let (tracks, clips) = parse_timeline_tracks(&table);

        assert_eq!(tracks.len(), 1);
        assert_eq!(clips.len(), 1, "only the one valid table clip is surfaced");
        assert_eq!(
            tracks[0].clip_count,
            clips.len(),
            "badge count must match the surfaced clip list, ignoring non-table junk"
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_inspector_duration_preserves_authored_precision() {
        // The inspector formats the duration from f64 so the displayed value
        // matches the value authored on disk; an f32 round-trip would truncate
        // 1234.5678 to 1234.5677.
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();

        let relative_path = "assets/timelines/Precise.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, "type = \"Timeline\"\nduration = 1234.5678\n").unwrap();
        import_project_asset(&mut state, relative_path, false).unwrap();

        let asset = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == relative_path)
            .unwrap();
        let duration = asset
            .inspector_fields
            .iter()
            .find(|field| field.group == "Timeline" && field.field_key == "duration")
            .unwrap();
        assert_eq!(duration.value, "1234.5678");
    }

    /// Create a project plus an empty timeline asset, returning its asset id and
    /// the absolute source path for the structural-edit tests.
    #[cfg(feature = "editor-package-acacia-timeline")]
    fn project_with_empty_timeline() -> (tempfile::TempDir, EditorState, String, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let relative_path = create_timeline_asset(&mut state, "Edit", 10.0).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == relative_path)
            .unwrap()
            .id
            .clone();
        let source_file = project_dir.join(&relative_path);
        (temp, state, asset_id, source_file)
    }

    /// Re-read a timeline source file and parse its tracks/clips, the same view
    /// the panel and inspector see.
    #[cfg(feature = "editor-package-acacia-timeline")]
    fn read_timeline_tracks(source_file: &Path) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
        let text = std::fs::read_to_string(source_file).unwrap();
        let table = text.parse::<toml::Table>().unwrap();
        parse_timeline_tracks(&table)
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn sample_timeline_table_evaluates_transform_position_curve() {
        let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 4.0
bindings = [{ id = "Cube", kind = "Entity", required = true }]

[[tracks]]
id = "t-pos"
name = "Move"
type = "TransformPosition"
binding = "Cube"

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 2.0, 0.0] }]
"#;
        let table = document.parse::<toml::Table>().unwrap();

        // Midpoint of the clip: half-way up the linear +Y ramp.
        let middle = sample_timeline_table(&table, 2.0);
        assert_eq!(middle.len(), 1);
        assert_eq!(middle[0].node, "Cube");
        match &middle[0].value {
            TimelineSampleValue::Position(position) => {
                assert!(
                    (position[1] - 1.0).abs() < 1e-5,
                    "y at t=2 is {}",
                    position[1]
                );
                assert!(position[0].abs() < 1e-5 && position[2].abs() < 1e-5);
            }
            other => panic!("expected a position sample, got {other:?}"),
        }

        // Clip start: the authored rest pose (keyframe 0).
        match sample_timeline_table(&table, 0.0).as_slice() {
            [edit] => match &edit.value {
                TimelineSampleValue::Position(position) => assert!(position[1].abs() < 1e-5),
                other => panic!("expected a position sample, got {other:?}"),
            },
            other => panic!("expected one edit at t=0, got {}", other.len()),
        }

        // The clip span is half-open `[0, 4)`: at and past its end no clip is
        // active, so the node keeps its authored value (no edit emitted).
        assert!(sample_timeline_table(&table, 4.0).is_empty());
        assert!(sample_timeline_table(&table, 9.0).is_empty());
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn sample_timeline_table_skips_muted_and_unbound_tracks() {
        let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 2.0

[[tracks]]
id = "t-muted"
name = "Muted"
type = "TransformPosition"
binding = "Cube"
muted = true

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [1.0, 0.0, 0.0] }]

[[tracks]]
id = "t-unbound"
name = "Unbound"
type = "TransformScale"

[[tracks.clips]]
id = "c1"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = [1.0, 1.0, 1.0] }, { time = 2.0, value = [2.0, 2.0, 2.0] }]
"#;
        let table = document.parse::<toml::Table>().unwrap();
        assert!(
            sample_timeline_table(&table, 1.0).is_empty(),
            "a muted track and a binding-less track produce no preview edits"
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn sample_timeline_table_evaluates_rotation_quaternion() {
        let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 2.0

[[tracks]]
id = "t-rot"
name = "Spin"
type = "TransformRotation"
binding = "Cube"

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 2.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }, { time = 2.0, value = [0.0, 0.0, 0.0, 1.0] }]
"#;
        let table = document.parse::<toml::Table>().unwrap();
        match sample_timeline_table(&table, 1.0).as_slice() {
            [edit] => match &edit.value {
                // Identity-to-identity slerp stays a unit quaternion at w = 1.
                TimelineSampleValue::Rotation(rotation) => {
                    assert!((rotation[3] - 1.0).abs() < 1e-5, "w is {}", rotation[3]);
                }
                other => panic!("expected a rotation sample, got {other:?}"),
            },
            other => panic!("expected one rotation edit, got {}", other.len()),
        }
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn sample_timeline_table_weight_blends_same_component_tracks() {
        // Two TransformPosition tracks drive the same node's position. At t=2 the
        // first samples y=2, the second y=4, both at weight 1. The runtime's
        // TimelineBlendCoordinator weight-averages them (y=3); the preview must
        // match that rather than last-write-wins (which would show y=4).
        let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 4.0

[[tracks]]
id = "t-a"
name = "Lift A"
type = "TransformPosition"
binding = "Cube"

[[tracks.clips]]
id = "a0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 4.0, 0.0] }]

[[tracks]]
id = "t-b"
name = "Lift B"
type = "TransformPosition"
binding = "Cube"

[[tracks.clips]]
id = "b0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 8.0, 0.0] }]
"#;
        let table = document.parse::<toml::Table>().unwrap();
        match sample_timeline_table(&table, 2.0).as_slice() {
            [edit] => {
                assert_eq!(edit.node, "Cube");
                match &edit.value {
                    TimelineSampleValue::Position(position) => assert!(
                        (position[1] - 3.0).abs() < 1e-5,
                        "two position tracks must weight-blend to y=3, got {}",
                        position[1]
                    ),
                    other => panic!("expected a position sample, got {other:?}"),
                }
            }
            other => panic!("expected one pooled position edit, got {}", other.len()),
        }
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    fn scene_node(name: &str, transform_3d: Option<acacia_node::Transform3DData>) -> NodeData {
        NodeData {
            id: Uuid::new_v4(),
            name: name.to_string(),
            order: 0,
            parent: None,
            dimension: Some(
                if transform_3d.is_some() {
                    "3d"
                } else {
                    "general"
                }
                .to_string(),
            ),
            transform_3d,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn apply_timeline_sample_patches_only_named_components() {
        let mut scene = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0x1),
                name: "Scene".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                scene_node(
                    "Cube",
                    Some(acacia_node::Transform3DData {
                        position: [0.0, 0.0, 0.0],
                        rotation: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                    }),
                ),
                scene_node("Floor", None),
            ],
        };
        let edits = vec![
            TimelineSampleEdit {
                node: "Cube".to_string(),
                value: TimelineSampleValue::Position([0.0, 2.0, 0.0]),
            },
            // No node named "Ghost": this edit must be dropped, not panic.
            TimelineSampleEdit {
                node: "Ghost".to_string(),
                value: TimelineSampleValue::Scale([9.0, 9.0, 9.0]),
            },
        ];
        apply_timeline_sample(&mut scene, &edits);

        let cube = &scene.nodes[0].transform_3d.as_ref().unwrap();
        assert_eq!(cube.position, [0.0, 2.0, 0.0], "position track applied");
        assert_eq!(cube.rotation, [0.0, 0.0, 0.0, 1.0], "rotation untouched");
        assert_eq!(cube.scale, [1.0, 1.0, 1.0], "scale untouched");
        // The general node never grows a 3D transform table.
        assert!(scene.nodes[1].transform_3d.is_none());
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn apply_timeline_sample_skips_ambiguous_names() {
        let mut scene = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0x1),
                name: "Scene".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                scene_node(
                    "Cube",
                    Some(acacia_node::Transform3DData {
                        position: [0.0, 0.0, 0.0],
                        rotation: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                    }),
                ),
                scene_node(
                    "Cube",
                    Some(acacia_node::Transform3DData {
                        position: [5.0, 5.0, 5.0],
                        rotation: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                    }),
                ),
            ],
        };
        let edits = vec![TimelineSampleEdit {
            node: "Cube".to_string(),
            value: TimelineSampleValue::Position([0.0, 2.0, 0.0]),
        }];
        apply_timeline_sample(&mut scene, &edits);
        // Neither duplicate-named node is moved -- an ambiguous binding is unsafe.
        assert_eq!(
            scene.nodes[0].transform_3d.as_ref().unwrap().position,
            [0.0, 0.0, 0.0]
        );
        assert_eq!(
            scene.nodes[1].transform_3d.as_ref().unwrap().position,
            [5.0, 5.0, 5.0]
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_add_track_and_clip_round_trip() {
        let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();

        let (op, track_id) =
            timeline_add_track(&mut state, &asset_id, "Hero Move", "TransformPosition").unwrap();
        assert!(op.has_effect());
        let (tracks, _) = read_timeline_tracks(&source_file);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, track_id);
        assert_eq!(tracks[0].name, "Hero Move");
        assert_eq!(tracks[0].type_name, "TransformPosition");
        assert!(!tracks[0].muted);
        assert!(!tracks[0].locked);

        let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 2.0, 3.5).unwrap();
        let (tracks, clips) = read_timeline_tracks(&source_file);
        assert_eq!(tracks[0].clip_count, 1);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].id, clip_id);
        assert_eq!(clips[0].track_id, track_id);
        assert_eq!(clips[0].start, 2.0);
        assert_eq!(clips[0].duration, 3.5);

        // The sibling inline collections written after `tracks` must stay at the
        // document root: converting `tracks = []` to a `[[tracks]]` section in
        // place would otherwise capture `markers`/`groups` into the last track.
        let table = std::fs::read_to_string(&source_file)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        for key in ["bindings", "markers", "groups"] {
            assert!(
                table.get(key).and_then(toml::Value::as_array).is_some(),
                "root collection '{key}' must survive a track edit"
            );
        }
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_add_clip_rejects_non_transform_track_type() {
        // A clip on a non-transform track would be written with no payload keys
        // and the strict runtime loader would reject the whole asset. The editor
        // must refuse rather than emit an unloadable file. (The asset stays
        // untouched because the journaled edit only writes on `Ok`.)
        let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
        let (_op, track_id) =
            timeline_add_track(&mut state, &asset_id, "Trigger", "Activation").unwrap();
        let before = std::fs::read_to_string(&source_file).unwrap();

        let result = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 1.0);
        assert!(
            matches!(result, Err(EditorProjectError::InvalidTimelineEdit(_))),
            "adding a clip to an Activation track must be rejected, got {result:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&source_file).unwrap(),
            before,
            "a rejected clip must not mutate the asset"
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_move_and_trim_clip_update_timing() {
        let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
        let (_op, track_id) =
            timeline_add_track(&mut state, &asset_id, "Cam", "TransformPosition").unwrap();
        let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 1.0, 2.0).unwrap();

        timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, 4.0).unwrap();
        let (_t, clips) = read_timeline_tracks(&source_file);
        assert_eq!(clips[0].start, 4.0);
        assert_eq!(clips[0].duration, 2.0, "move leaves duration intact");

        timeline_trim_clip(&mut state, &asset_id, &track_id, &clip_id, 4.5, 0.75).unwrap();
        let (_t, clips) = read_timeline_tracks(&source_file);
        assert_eq!(clips[0].start, 4.5);
        assert_eq!(clips[0].duration, 0.75);
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_remove_clip_and_track() {
        let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
        let (_op, track_id) =
            timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();
        let (_op, clip_a) = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 1.0).unwrap();
        let (_op, clip_b) = timeline_add_clip(&mut state, &asset_id, &track_id, 2.0, 1.0).unwrap();

        timeline_remove_clip(&mut state, &asset_id, &track_id, &clip_a).unwrap();
        let (_t, clips) = read_timeline_tracks(&source_file);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].id, clip_b, "removing clip_a leaves clip_b");

        timeline_remove_track(&mut state, &asset_id, &track_id).unwrap();
        let (tracks, clips) = read_timeline_tracks(&source_file);
        assert!(tracks.is_empty());
        assert!(
            clips.is_empty(),
            "removing the track drops its remaining clip"
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_add_and_remove_marker() {
        let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
        let (_op, marker_id) = timeline_add_marker(&mut state, &asset_id, "Beat", 3.0).unwrap();

        let table = std::fs::read_to_string(&source_file)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        let markers = table
            .get("markers")
            .and_then(toml::Value::as_array)
            .unwrap();
        assert_eq!(markers.len(), 1);
        assert_eq!(
            markers[0].get("id").and_then(toml::Value::as_str),
            Some(marker_id.as_str())
        );
        assert_eq!(
            markers[0].get("name").and_then(toml::Value::as_str),
            Some("Beat")
        );

        timeline_remove_marker(&mut state, &asset_id, &marker_id).unwrap();
        let table = std::fs::read_to_string(&source_file)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        // Removing the last marker empties the array-of-tables, which serializes
        // to nothing; an absent key is equivalent to an empty marker list.
        let markers = table.get("markers").and_then(toml::Value::as_array);
        assert!(markers.map_or(true, |m| m.is_empty()), "no markers remain");
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_clip_edit_undo_and_redo_restore_bytes() {
        let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
        let (_op, track_id) =
            timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();
        let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 1.0, 2.0).unwrap();

        let before = std::fs::read(&source_file).unwrap();
        let op = timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, 5.0).unwrap();
        let after = std::fs::read(&source_file).unwrap();
        assert_ne!(before, after);
        assert!(op.has_effect());

        op.undo().unwrap();
        assert_eq!(
            std::fs::read(&source_file).unwrap(),
            before,
            "undo restores the pre-move bytes"
        );

        op.redo().unwrap();
        assert_eq!(
            std::fs::read(&source_file).unwrap(),
            after,
            "redo reapplies the move"
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_add_track_preserves_existing_tracks_and_comments() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let relative_path = "assets/timelines/Hand.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"Timeline\"\n\
             duration = 4.0\n\n\
             # keep this comment\n\
             [[tracks]]\n\
             id = \"t0\"\n\
             name = \"Existing\"\n\
             type = \"TransformPosition\"\n\
             muted = false\n\
             locked = false\n\n\
             [[tracks.clips]]\n\
             id = \"c0\"\n\
             start = 0.0\n\
             duration = 1.0\n",
        )
        .unwrap();
        let asset_id = import_project_asset(&mut state, relative_path, false)
            .unwrap()
            .to_string();

        timeline_add_track(&mut state, &asset_id, "Added", "Opacity").unwrap();

        let text = std::fs::read_to_string(&source).unwrap();
        assert!(text.contains("# keep this comment"), "comment preserved");
        assert!(text.contains("id = \"t0\""));
        assert!(text.contains("name = \"Existing\""));
        let (tracks, clips) = read_timeline_tracks(&source);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].id, "t0");
        assert_eq!(tracks[1].name, "Added");
        assert_eq!(tracks[1].type_name, "Opacity");
        assert_eq!(
            clips.len(),
            1,
            "existing clip preserved, new track has none"
        );
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_edits_reject_invalid_targets_and_values() {
        let (_temp, mut state, asset_id, _source) = project_with_empty_timeline();
        let (_op, track_id) =
            timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();

        let err = timeline_add_clip(&mut state, &asset_id, "missing-track", 0.0, 1.0).unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::TimelineTrackNotFound { .. }
        ));

        let err =
            timeline_move_clip(&mut state, &asset_id, &track_id, "missing-clip", 1.0).unwrap_err();
        assert!(matches!(
            err,
            EditorProjectError::TimelineClipNotFound { .. }
        ));

        let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 1.0).unwrap();
        let err = timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, -1.0).unwrap_err();
        assert!(matches!(err, EditorProjectError::InvalidTimelineEdit(_)));

        let err = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 0.0).unwrap_err();
        assert!(matches!(err, EditorProjectError::InvalidTimelineEdit(_)));
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_edit_rejects_non_timeline_asset() {
        let (_temp, mut state, asset_id, _source) = project_with_material();
        let err = timeline_add_track(&mut state, &asset_id, "X", "TransformPosition").unwrap_err();
        assert!(matches!(err, EditorProjectError::NotEditableDataAsset(_)));
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    #[test]
    fn timeline_move_clip_to_same_start_is_no_op() {
        let (_temp, mut state, asset_id, _source) = project_with_empty_timeline();
        let (_op, track_id) =
            timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();
        let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 2.0, 1.0).unwrap();

        let op = timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, 2.0).unwrap();
        assert!(
            !op.has_effect(),
            "moving a clip to its current start changes nothing"
        );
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
        std::fs::write(
            project_dir.join("assets/custom/player.node_asset"),
            "node_asset",
        )
        .unwrap();
        register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.node_asset")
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
    /// header carries. `icon` is a typed `AssetRef<TextureAsset>` emitted with
    /// the canonical `Texture` catalog key.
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
                                "id": "ca8a3842-6b76-5869-93c2-15a943395265",
                                "key": "Texture"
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
            "assets/worlds/level.acacia",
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
    fn data_asset_engine_type_shows_engine_hint_not_build_prompt() {
        // An engine-defined data type (Acacia.Engine namespace) is never harvested
        // into the project's script manifest, so the "Build Scripts" advice would
        // never clear. It must show the engine-type hint instead, even when scripts
        // HAVE been built (a non-empty manifest that simply does not list it).
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            Some(DATA_MANIFEST_FIXTURE),
            "assets/data/input.acaciadata",
            "type = \"Acacia.Engine.InputSettings\"\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
        assert!(
            hint.value.contains("engine-defined data type"),
            "engine type hint, got: {}",
            hint.value
        );
        // The misleading script-build prompt must NOT appear for an engine type.
        assert!(!hint.value.contains("Build Scripts"));
    }

    #[test]
    fn data_asset_engine_type_skips_build_prompt_even_with_empty_manifest() {
        // The engine-type hint wins regardless of whether scripts were ever built:
        // a build can never resolve an engine type, so it must not be advertised.
        let (_temp, state, asset_id, _file) = project_with_data_asset(
            None,
            "assets/data/physics.acaciadata",
            "type = \"Acacia.Engine.Physics2DSettings\"\n",
        );
        let rows = inspector_rows_for(&state, &asset_id);
        let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
        assert!(hint.value.contains("engine-defined data type"));
        assert!(!hint.value.contains("Build Scripts"));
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
        assert_eq!(icon.asset_type.as_deref(), Some("Texture"));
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
        assert_eq!(icon.asset_type.as_deref(), Some("Texture"));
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
    fn video_clip_asset_exposes_read_only_preview_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path();
        let source_dir = project_dir.join("assets/videos");
        std::fs::create_dir_all(&source_dir).unwrap();
        std::fs::write(source_dir.join("clip.gif"), tiny_gif_bytes()).unwrap();

        let fields = video_inspector_fields(project_dir, "assets/videos/clip.gif", "VideoClip");
        let row = |name: &str| {
            fields
                .iter()
                .find(|field| field.group == "Video Preview" && field.name == name)
                .unwrap_or_else(|| panic!("missing Video Preview/{name} row"))
        };

        assert_eq!(row("Status").value, "Ready");
        assert_eq!(row("Codec").value, "Gif");
        assert_eq!(row("Resolution").value, "4 x 4");
        assert_eq!(row("Frames").value, "2");
        assert_eq!(row("Audio").value, "No");
        assert!(fields.iter().all(|field| !field.editable));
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
        // Max Size is an unsigned import field, so it renders through the
        // digit-only integer widget rather than the free-text field.
        let max_size = rows.iter().find(|f| f.field_key == "max_size").unwrap();
        assert_eq!(max_size.editor_kind, "int");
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

    #[cfg(feature = "editor-package-acacia-audio")]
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
    fn editor_script_build_uses_manifest_package_defines() {
        let manifest = ProjectManifest::from_toml(
            r#"[project]
name = "package-defines"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [
  "acacia-input",
  "acacia-render2d",
  "acacia-ui",
]
"#,
        )
        .unwrap();

        let defines = managed_package_defines_for_manifest(&manifest).unwrap();
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
        assert_eq!(
            msbuild_property_arg("AcaciaEnginePackageDefines", &defines),
            format!(
                "-p:AcaciaEnginePackageDefines={}",
                defines.replace('%', "%25").replace(';', "%3B")
            )
        );
    }

    #[test]
    fn ensure_source_generator_dll_aborts_when_already_cancelled() {
        // The generator rebuild is a cancellable build stage: a handle tripped
        // before it runs must short-circuit with BuildCancelled, never shelling
        // out to dotnet. This pins it into the cooperative-cancel contract the
        // rest of run_build_scripts_blocking follows.
        let handle = BuildCancelHandle::new();
        handle.cancel();
        let result = ensure_source_generator_dll(&handle, &std::env::temp_dir());
        assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
    }

    #[test]
    fn ensure_source_generator_dll_targets_workspace_generator_csproj() {
        // The staleness fix hinges on rebuilding the exact csproj whose Debug
        // output the editor's Directory.Build.props references as a prebuilt
        // analyzer. Assert that path resolves to the in-tree generator project so
        // a refactor of the workspace layout can't silently sever the rebuild.
        let generator_project =
            workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
        assert!(
            generator_project.exists(),
            "generator csproj should resolve from the workspace root: {}",
            generator_project.display()
        );
    }

    #[test]
    fn editor_dotnet_tools_resolve_bundled_tools_without_workspace_rebuild() {
        let temp = tempfile::tempdir().unwrap();
        let engine_dll = temp.path().join("Acacia.Engine.dll");
        let source_generator_dll = temp.path().join("Acacia.SourceGenerator.dll");
        let field_scanner_dll = temp.path().join("FieldScanner.dll");
        std::fs::write(&engine_dll, b"engine").unwrap();
        std::fs::write(&source_generator_dll, b"source-generator").unwrap();
        std::fs::write(&field_scanner_dll, b"field-scanner").unwrap();

        let tools = resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::AppBundle,
            &[temp.path().to_path_buf()],
        )
        .expect("bundled tool directory should resolve");

        assert_eq!(tools.source, EditorDotnetToolSource::AppBundle);
        assert!(!tools.can_rebuild_workspace_projects());
        assert_eq!(tools.engine_paths.engine_dll, engine_dll);
        assert_eq!(
            tools.engine_paths.source_generator_dll.as_deref(),
            Some(source_generator_dll.as_path())
        );
        assert_eq!(
            tools.field_scanner_dll.as_deref(),
            Some(field_scanner_dll.as_path())
        );
    }

    #[test]
    fn editor_dotnet_tools_workspace_source_allows_rebuild() {
        let temp = tempfile::tempdir().unwrap();
        let engine_dll = temp.path().join("Acacia.Engine.dll");
        std::fs::write(&engine_dll, b"engine").unwrap();

        let tools = resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::Workspace,
            &[temp.path().to_path_buf()],
        )
        .expect("workspace engine DLL should resolve");

        assert_eq!(tools.source, EditorDotnetToolSource::Workspace);
        assert!(tools.can_rebuild_workspace_projects());
        assert_eq!(tools.engine_paths.engine_dll, engine_dll);
        assert!(tools.engine_paths.source_generator_dll.is_none());
        assert!(tools.field_scanner_dll.is_none());
    }

    #[test]
    fn editor_dotnet_tools_explicit_engine_can_use_separate_generator_candidate() {
        let temp = tempfile::tempdir().unwrap();
        let engine_dir = temp.path().join("engine");
        let generator_dir = temp.path().join("generator");
        let scanner_dir = temp.path().join("scanner");
        std::fs::create_dir_all(&engine_dir).unwrap();
        std::fs::create_dir_all(&generator_dir).unwrap();
        std::fs::create_dir_all(&scanner_dir).unwrap();

        let engine_dll = engine_dir.join("Acacia.Engine.dll");
        let source_generator_dll = generator_dir.join("Acacia.SourceGenerator.dll");
        let field_scanner_dll = scanner_dir.join("FieldScanner.dll");
        std::fs::write(&engine_dll, b"engine").unwrap();
        std::fs::write(&source_generator_dll, b"source-generator").unwrap();
        std::fs::write(&field_scanner_dll, b"field-scanner").unwrap();

        let tools = resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::ExplicitEngineDir,
            &[engine_dir, generator_dir, scanner_dir],
        )
        .expect("explicit engine with separate tool dirs should resolve");

        assert_eq!(tools.source, EditorDotnetToolSource::ExplicitEngineDir);
        assert!(!tools.can_rebuild_workspace_projects());
        assert_eq!(tools.engine_paths.engine_dll, engine_dll);
        assert_eq!(
            tools.engine_paths.source_generator_dll.as_deref(),
            Some(source_generator_dll.as_path())
        );
        assert_eq!(
            tools.field_scanner_dll.as_deref(),
            Some(field_scanner_dll.as_path())
        );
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

    /// The path-inferred kind for a `.acacia` node file is the canonical "Node"
    /// string — identical to the registry/importer `type_name` (`acacia-import`'s
    /// NodeImporter). Both the never-built (path-inferred) and registered paths
    /// must produce the SAME kind so the Instantiate menu and the instantiate
    /// gate, which match exactly one value, fire for either. This pins the unified
    /// constant against a regression back to the old "Node File" outlier.
    #[test]
    fn node_file_infers_the_canonical_node_kind() {
        assert_eq!(infer_asset_kind("assets/worlds/level.acacia"), "Node");
        assert_eq!(infer_asset_kind("player.acacia"), "Node");
        // Sibling kinds are unaffected by the unification.
        assert_eq!(infer_asset_kind("ui/main.acaciadata"), "Data");
        assert_eq!(infer_asset_kind("ui/hud.html"), "UIDocument");
        assert_eq!(infer_asset_kind("ui/theme.css"), "CSS");
        assert_eq!(infer_asset_kind("art/wall.acacia-material"), "Material");
        assert_eq!(infer_asset_kind("scripts/Enemy.cs"), "Script");
    }

    #[test]
    fn create_ui_document_writes_stable_element_ids() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

        let path = create_ui_document_asset(&mut state, "hud").unwrap();
        let file = temp.path().join(&path);
        let markup = std::fs::read_to_string(&file).unwrap();

        assert_eq!(path, "assets/ui/hud.html");
        assert!(markup.contains("<html>"));
        assert!(markup.contains("<body>"));
        assert!(markup.contains("data-acacia-id=\"panel-root\""));
        assert!(markup.contains("data-acacia-id=\"button\""));
        let asset = state
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == path)
            .expect("created UI document should be registered");
        assert_eq!(asset.kind, "UIDocument");
    }

    #[test]
    fn edit_ui_document_stylesheet_field_journaled_rewrites_linked_css() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

        let path = create_ui_document_asset(&mut state, "hud").unwrap();
        let file = temp.path().join(&path);
        let css_file = file.parent().unwrap().join("theme.css");
        std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
        let markup = std::fs::read_to_string(&file).unwrap().replace(
            "<head>",
            "<head>\n    <link rel=\"stylesheet\" href=\"theme.css\" />",
        );
        std::fs::write(&file, markup).unwrap();
        refresh_project_assets(&mut state).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone();

        let operation = edit_ui_document_stylesheet_field_journaled(
            &mut state,
            &asset_id,
            "theme.css",
            "decl:0:0",
            "#fff",
        )
        .unwrap();

        assert!(operation.has_effect());
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".panel {\n  color: #fff;\n}\n"
        );

        operation.undo().unwrap();
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".panel {\n  color: white;\n}\n"
        );

        operation.redo().unwrap();
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".panel {\n  color: #fff;\n}\n"
        );
    }

    #[test]
    fn edit_css_stylesheet_field_journaled_rewrites_css_asset() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        create_project_into_state(&mut state, &project_dir, ProjectTemplate::Default).unwrap();
        let css_file = project_dir.join("assets/ui/theme.css");
        std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
        std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
        refresh_project_assets(&mut state).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/ui/theme.css")
            .expect("CSS asset should be imported")
            .id
            .clone();

        let operation =
            edit_css_stylesheet_field_journaled(&mut state, &asset_id, "decl:0:0", "#fff").unwrap();

        assert!(operation.has_effect());
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".panel {\n  color: #fff;\n}\n"
        );

        operation.undo().unwrap();
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".panel {\n  color: white;\n}\n"
        );

        operation.redo().unwrap();
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".panel {\n  color: #fff;\n}\n"
        );
    }

    #[test]
    fn set_ui_document_style_property_journaled_rewrites_embedded_css() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

        let path = create_ui_document_asset(&mut state, "hud").unwrap();
        let file = temp.path().join(&path);
        refresh_project_assets(&mut state).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone();

        let operation = set_ui_document_style_property_journaled(
            &mut state,
            &asset_id,
            "panel-root",
            "padding",
            "16px",
        )
        .unwrap();

        assert!(operation.has_effect());
        let markup = std::fs::read_to_string(&file).unwrap();
        assert!(markup.contains("#panel-root { padding: 16px; }"));
        assert!(markup.contains("<style>"));

        operation.undo().unwrap();
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("#panel-root { padding: 12px; }"));
    }

    #[test]
    fn set_ui_document_style_property_journaled_adds_missing_property_to_linked_css() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

        let path = create_ui_document_asset(&mut state, "hud").unwrap();
        let file = temp.path().join(&path);
        let css_file = file.parent().unwrap().join("theme.css");
        std::fs::write(&css_file, ".root {\n  color: white;\n}\n").unwrap();
        let markup = std::fs::read_to_string(&file).unwrap().replace(
            "</head>",
            "    <link rel=\"stylesheet\" href=\"theme.css\" />\n  </head>",
        );
        std::fs::write(&file, markup).unwrap();
        refresh_project_assets(&mut state).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone();

        let operation = set_ui_document_style_property_journaled(
            &mut state, &asset_id, "button", "width", "144px",
        )
        .unwrap();

        assert!(operation.has_effect());
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".root {\n  color: white;\n}\n\n#button {\n  width: 144px;\n}\n"
        );

        operation.undo().unwrap();
        assert_eq!(
            std::fs::read_to_string(&css_file).unwrap(),
            ".root {\n  color: white;\n}\n"
        );
    }

    #[test]
    fn edit_ui_document_stylesheet_field_journaled_rejects_non_css_href() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

        let path = create_ui_document_asset(&mut state, "hud").unwrap();
        let file = temp.path().join(&path);
        let style_file = file.parent().unwrap().join("theme.style");
        std::fs::write(&style_file, ".panel {\n  color: white;\n}\n").unwrap();
        let markup = std::fs::read_to_string(&file).unwrap().replace(
            "<head>",
            "<head>\n    <link rel=\"stylesheet\" href=\"theme.style\" />",
        );
        std::fs::write(&file, markup).unwrap();
        refresh_project_assets(&mut state).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone();

        let error = edit_ui_document_stylesheet_field_journaled(
            &mut state,
            &asset_id,
            "theme.style",
            "decl:0:0",
            "#fff",
        )
        .unwrap_err();

        assert!(matches!(
            error,
            EditorProjectError::InvalidUiStylesheetHref { .. }
        ));
    }

    #[test]
    fn edit_node_asset_node_field_journaled_rewrites_node_file() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
        let node_id = Uuid::from_u128(0x2222);
        let node_file = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0x1111),
                name: "Card".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: node_id,
                name: "Card".to_string(),
                order: 0,
                parent: None,
                dimension: Some("general".to_string()),
                transform_3d: None,
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        };
        let path = write_node_asset(&mut state, "card", &node_file).unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone();
        let file = temp.path().join(&path);

        let operation = edit_node_asset_node_field_journaled(
            &mut state,
            &asset_id,
            &node_id.to_string(),
            "name",
            "Renamed Card",
        )
        .unwrap();

        assert!(operation.has_effect());
        let edited = std::fs::read_to_string(&file).unwrap();
        assert!(edited.contains("name = \"Renamed Card\""));

        operation.undo().unwrap();
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("name = \"Card\""));

        operation.redo().unwrap();
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("name = \"Renamed Card\""));
    }

    #[test]
    fn edit_node_asset_node_field_rejects_noncanonical_registry_type() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
        let node_id = Uuid::from_u128(0x2222);
        let node_file = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0x1111),
                name: "Card".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: node_id,
                name: "Card".to_string(),
                order: 0,
                parent: None,
                dimension: Some("general".to_string()),
                transform_3d: None,
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        };
        let relative_path = "assets/node-assets/card.acacia";
        let node_path = temp.path().join(relative_path);
        std::fs::create_dir_all(node_path.parent().unwrap()).unwrap();
        write_node_file(&node_path, &node_file).unwrap();
        let mut registry = AssetRegistry::new();
        let asset_id = registry.register_with_type(relative_path, "UIDocument");
        write_asset_registry(&temp.path().join("assets.registry"), &registry).unwrap();

        let result = edit_node_asset_node_field_journaled(
            &mut state,
            &asset_id.to_string(),
            &node_id.to_string(),
            "name",
            "Renamed Card",
        );

        assert!(matches!(
            result,
            Err(EditorProjectError::NotEditableNodeAsset(id)) if id == asset_id.to_string()
        ));
        assert!(std::fs::read_to_string(node_path)
            .unwrap()
            .contains("name = \"Card\""));
    }

    #[test]
    fn edit_ui_document_element_field_journaled_rewrites_markup() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = EditorState::default();
        state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
        let path = create_ui_document_asset(&mut state, "hud").unwrap();
        let asset_id = state
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone();
        let file = temp.path().join(&path);

        let operation = edit_ui_document_element_field_journaled(
            &mut state, &asset_id, "button", "text", "Play",
        )
        .unwrap();

        assert!(operation.has_effect());
        let edited = std::fs::read_to_string(&file).unwrap();
        assert!(edited.contains(">Play</button>"));
        assert!(edited.contains("data-acacia-id=\"button\""));

        operation.undo().unwrap();
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains(">Click</button>"));

        operation.redo().unwrap();
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains(">Play</button>"));
    }

    #[test]
    fn prepare_platform_build_params_rejects_empty_project() {
        // An empty project path means nothing is open; this must be caught on the
        // UI thread before any worker spawns, surfacing in the Build window.
        let result = prepare_platform_build_params("", "macos", "dev", false);
        assert!(matches!(result, Err(PlatformBuildError::NoOpenProject)));
    }

    #[test]
    fn which_on_path_resolves_shell() {
        // `sh` is on PATH on every unix host the editor builds for; prove the PATH
        // walk in resolve_acacia_binary's fallback actually finds an executable.
        assert!(which_on_path("sh").is_some());
        assert!(which_on_path("definitely-not-a-real-binary-xyz").is_none());
    }

    #[test]
    fn run_streaming_command_streams_lines_in_order() {
        // Stand-in for `acacia build`: three echoed lines must surface through the
        // reader-thread + channel path in arrival order, proving the streaming
        // seam delivers each line to `on_line` rather than buffering to the end.
        let handle = BuildCancelHandle::new();
        let mut command = Command::new("sh");
        command.arg("-c").arg("echo one; echo two; echo three");
        let mut lines = Vec::new();
        let status = run_streaming_command(command, &handle, |line| lines.push(line))
            .expect("sh should run");
        assert!(status.success());
        assert_eq!(lines, vec!["one", "two", "three"]);
    }

    #[test]
    fn run_streaming_command_kills_live_child_on_cancel() {
        // Stand-in for a long platform build: `sleep 30` would block for 30s if not
        // killed. Trip the handle shortly after spawn; the streaming runner must
        // kill the parked child and return Cancelled well before the sleep elapses.
        let handle = BuildCancelHandle::new();
        let canceller = handle.clone();
        let killer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            canceller.cancel();
        });

        let mut command = Command::new("sleep");
        command.arg("30");
        let start = std::time::Instant::now();
        let result = run_streaming_command(command, &handle, |_| {});
        let elapsed = start.elapsed();
        killer.join().unwrap();

        assert!(matches!(result, Err(PlatformBuildError::Cancelled)));
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "cancel did not kill the child promptly: {elapsed:?}"
        );
    }

    #[test]
    fn run_streaming_command_does_not_wedge_when_a_grandchild_holds_the_pipe() {
        // Stand-in for `acacia run` forking the adb daemon: `sleep 5 &` is
        // backgrounded by the shell and inherits the stdout pipe, so the pipe
        // stays open for 5s after the direct child (`sh`) exits. An unconditional
        // reader join would block the worker the full 5s; the bounded wait must
        // return shortly after the child exits, well before the grandchild dies.
        let handle = BuildCancelHandle::new();
        let mut command = Command::new("sh");
        command.arg("-c").arg("sleep 5 & echo hi");
        let mut lines = Vec::new();
        let start = std::time::Instant::now();
        let status = run_streaming_command(command, &handle, |line| lines.push(line))
            .expect("sh should run");
        let elapsed = start.elapsed();
        assert!(status.success());
        assert!(lines.iter().any(|l| l == "hi"), "expected the echoed line");
        // Bounded wait is 2s; allow slack but prove we did not wait out the 5s
        // grandchild.
        assert!(
            elapsed < std::time::Duration::from_secs(4),
            "reader join wedged on the grandchild-held pipe: {elapsed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cancel_kills_the_whole_process_group_not_just_the_child() {
        // `sh` backgrounds a `sleep` -- a grandchild that survives killing only
        // the direct child -- prints its pid, then waits. Because the child is
        // spawned in its own process group, cancel() must SIGKILL the whole
        // group, reaping the grandchild too. Without process-group isolation the
        // `sleep` would outlive the cancel and this test would fail.
        let handle = BuildCancelHandle::new();
        let mut command = Command::new("sh");
        command.arg("-c").arg("sleep 30 & echo $!; wait");

        let (pid_tx, pid_rx) = std::sync::mpsc::channel::<i32>();
        let canceller = handle.clone();
        let runner = std::thread::spawn(move || {
            let mut sent = false;
            let _ = run_streaming_command(command, &canceller, |line| {
                if !sent {
                    if let Ok(pid) = line.trim().parse::<i32>() {
                        let _ = pid_tx.send(pid);
                        sent = true;
                    }
                }
            });
        });

        let grandchild = pid_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("grandchild pid line");
        // Alive right now (`kill -0` probes existence without signalling).
        assert_eq!(
            unsafe { libc::kill(grandchild, 0) },
            0,
            "grandchild should be alive before cancel"
        );

        handle.cancel();
        runner.join().unwrap();

        // After the group kill the grandchild must be gone. Poll for the
        // reparent + reap (`kill -0` returns -1/ESRCH once it is reaped).
        let mut alive = true;
        for _ in 0..200 {
            if unsafe { libc::kill(grandchild, 0) } != 0 {
                alive = false;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!alive, "grandchild {grandchild} survived the group cancel");
    }

    #[test]
    fn run_platform_build_blocking_short_circuits_when_cancelled() {
        // A handle already tripped before launch must never spawn the CLI; the
        // bogus binary path would otherwise produce a Spawn error instead.
        let handle = BuildCancelHandle::new();
        handle.cancel();
        let params = PlatformBuildParams {
            project_dir: PathBuf::from("/this/path/does/not/exist"),
            acacia_bin: PathBuf::from("/nonexistent/acacia"),
            target: "macos".to_string(),
            profile: "dev".to_string(),
            run: false,
        };
        let result = run_platform_build_blocking(&params, &handle, |_| {});
        assert!(matches!(result, Err(PlatformBuildError::Cancelled)));
    }
}
