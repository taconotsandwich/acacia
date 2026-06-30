use std::ops::Range;
use std::path::{Path, PathBuf};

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
    InspectorField, Node,
};
#[cfg(test)]
use crate::state::{
    NodeDimension, ScriptBehaviorEntry, ScriptDimension, TimelineClipView, TimelineSampleEdit,
    TimelineSampleValue, TimelineTrackView,
};

#[path = "project/build.rs"]
mod build;
#[path = "project/paths.rs"]
mod paths;
#[path = "project/scripts.rs"]
mod scripts;
#[path = "project/timeline.rs"]
mod timeline;
pub use build::{
    build_project_player, build_project_scripts, player_build_args, prepare_build_scripts_params,
    prepare_platform_build_params, run_build_scripts_blocking, run_platform_build_blocking,
    BuildCancelHandle, BuildOutcome, BuildScriptsParams, PlatformBuildError, PlatformBuildParams,
    PlatformBuildSummary, PlayerBuildOptions,
};
#[cfg(test)]
use build::{
    ensure_source_generator_dll, managed_package_defines_for_manifest, msbuild_property_arg,
    resolve_editor_dotnet_tools_from_candidates, run_cancellable_command, run_streaming_command,
    which_on_path, workspace_root, EditorDotnetToolSource,
};
use build::{resolve_engine_paths, write_directory_build_props_if_available};
use paths::{
    apply_asset_file_moves, asset_name, editor_asset_trash_file, existing_project_relative_file,
    infer_asset_kind, is_css_stylesheet_path, is_node_asset_path, is_ui_document_path,
    normalize_asset_file_name, normalize_asset_labels, normalize_asset_path,
    normalize_script_class_name, open_project_dir_from_state, parse_asset_id, parse_bool_field,
    project_script_namespace, registry_from_entries, remove_asset_entries_for_delete,
    retarget_same_source_asset_entries, script_template, source_path_from_registry_path,
    writable_project_relative_file, write_project_file_atomically,
};
use scripts::{
    descriptor_status_console, load_script_behavior_manifest, report_descriptor_manifest_status,
    script_manifest_console_level, EDITOR_SCRIPT_OUTPUT_DIR,
};
#[cfg(test)]
use scripts::{
    load_script_field_descriptors, parse_script_field_descriptors, DescriptorManifestStatus,
    BEHAVIOR_MANIFEST_FILE, DESCRIPTOR_MANIFEST_FILE,
};
#[cfg(test)]
use std::process::Command;
#[cfg(test)]
use timeline::parse_timeline_tracks;
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
use timeline::sample_timeline_table;
pub(crate) use timeline::{
    animation_clip2d_set_key_duration, animation_clip2d_set_sample_rate,
    animation_clip3d_set_sample_rate, selected_animation_view, selected_timeline_view,
};
use timeline::{
    animation_clip_inspector_fields, set_project_timeline_field_journaled,
    timeline_inspector_fields,
};
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) use timeline::{apply_timeline_sample, sample_selected_timeline};
pub use timeline::{
    timeline_add_clip, timeline_add_marker, timeline_add_track, timeline_move_clip,
    timeline_remove_clip, timeline_remove_marker, timeline_remove_track, timeline_trim_clip,
};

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

#[cfg(test)]
#[path = "project/tests.rs"]
mod tests;
