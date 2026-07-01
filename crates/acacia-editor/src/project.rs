use std::path::{Path, PathBuf};

#[cfg(test)]
use acacia_asset::AssetKey;
#[cfg(test)]
use acacia_asset::{
    registry::{AssetRegistry, RegistryEntry},
    ImportManifest, PlatformProfile,
};
use acacia_core::AssetId;
#[cfg(test)]
use acacia_import::{compute_input_fingerprint, ImporterRegistry};
use acacia_node::{read_node_file, write_node_file, NodeFile};
use acacia_project::{manifest::ProjectManifest, scaffold};

/// Which scaffold variant a New Project request should emit. Re-exported from
/// `acacia_project` so the editor shell can select a template without taking a
/// direct dependency on `acacia-project`.
pub use acacia_project::scaffold::Template as ProjectTemplate;

#[cfg(test)]
use crate::data_fields::DataAssetManifest;
#[cfg(test)]
use crate::state::{AssetEntry, AssetLifecycleState, InspectorField};
use crate::state::{ConsoleLevel, EditorState, Node};
#[cfg(test)]
use crate::state::{NodeDimension, ScriptBehaviorEntry, ScriptDimension};
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
use crate::state::{TimelineClipView, TimelineSampleEdit, TimelineSampleValue, TimelineTrackView};

#[path = "project/asset_create.rs"]
mod asset_create;
#[path = "project/asset_field_dispatch.rs"]
mod asset_field_dispatch;
#[path = "project/asset_field_edit.rs"]
mod asset_field_edit;
#[path = "project/asset_lifecycle.rs"]
mod asset_lifecycle;
#[path = "project/asset_registry.rs"]
mod asset_registry;
#[path = "project/build.rs"]
mod build;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "project/css_authoring.rs"]
mod css_authoring;
#[path = "project/data_inspector.rs"]
mod data_inspector;
#[path = "project/error.rs"]
mod error;
#[path = "project/import_edit.rs"]
mod import_edit;
#[path = "project/import_inspector.rs"]
mod import_inspector;
#[path = "project/journal.rs"]
mod journal;
#[path = "project/material_inspector.rs"]
mod material_inspector;
#[path = "project/node_asset.rs"]
mod node_asset;
#[path = "project/paths.rs"]
mod paths;
#[path = "project/scripts.rs"]
mod scripts;
#[path = "project/settings.rs"]
mod settings;
#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-timeline"
))]
#[path = "project/timeline.rs"]
mod timeline;
#[path = "project/toml_edit_value.rs"]
mod toml_edit_value;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "project/ui_authoring.rs"]
mod ui_authoring;
#[path = "project/video_inspector.rs"]
mod video_inspector;
pub use asset_create::{create_data_asset, create_material_asset};
pub use asset_field_dispatch::set_project_asset_field_journaled;
pub(super) use asset_lifecycle::{
    asset_entries_from_registry, asset_entry_from_registry_entry, import_project_file,
    load_asset_registry, load_asset_registry_with_scan, load_data_asset_manifest,
    read_asset_registry, read_import_manifest, refresh_data_asset_type_names,
    stale_source_paths_from_assets, write_asset_registry, AssetLifecycleScan,
};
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
#[cfg(feature = "editor-package-acacia-ui")]
pub use css_authoring::edit_css_stylesheet_field_journaled;
#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-timeline"
))]
use data_inspector::read_data_document;
#[cfg(test)]
use data_inspector::{data_inspector_fields, data_kind_label, DATA_HINT_GROUP};
pub use error::EditorProjectError;
use journal::{AssetFileMove, AssetFileRewrite};
pub use journal::{AssetFilesystemOperation, SettingsFileRewrite};
pub use node_asset::{
    edit_node_asset_node_field_journaled, write_existing_node_asset, write_node_asset,
};
#[cfg(test)]
use paths::{apply_asset_file_moves, infer_asset_kind, registry_from_entries};
use paths::{
    existing_project_relative_file, normalize_asset_path, normalize_script_class_name,
    open_project_dir_from_state, parse_asset_id, project_script_namespace,
    resolve_asset_source_file, script_template, source_path_from_registry_path,
    writable_project_relative_file,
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
pub use settings::set_project_setting_journaled;
#[cfg(test)]
use std::process::Command;
#[cfg(test)]
use timeline::animation_clip_inspector_fields;
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
use timeline::parse_timeline_tracks;
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
use timeline::sample_timeline_table;
#[cfg(feature = "editor-package-acacia-animation")]
pub(crate) use timeline::{
    animation_clip2d_set_key_duration, animation_clip2d_set_sample_rate,
    animation_clip3d_set_sample_rate, selected_animation_view,
};
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) use timeline::{
    apply_timeline_sample, sample_selected_timeline, selected_timeline_view,
};
#[cfg(feature = "editor-package-acacia-timeline")]
pub use timeline::{
    timeline_add_clip, timeline_add_marker, timeline_add_track, timeline_move_clip,
    timeline_remove_clip, timeline_remove_marker, timeline_remove_track, timeline_trim_clip,
};
#[cfg(feature = "editor-package-acacia-ui")]
pub use ui_authoring::{
    create_ui_document_asset, edit_ui_document_element_field_journaled,
    edit_ui_document_stylesheet_field_journaled, insert_ui_document_element_template_journaled,
    prepare_ui_document_authoring_ids_journaled, set_ui_document_style_property_journaled,
};
#[cfg(test)]
use video_inspector::video_inspector_fields;

pub use asset_registry::{
    delete_project_asset, delete_project_asset_journaled, get_project_asset_by_path,
    move_project_asset, move_project_asset_journaled, refresh_project_assets,
    refresh_project_assets_after_script_build, refresh_project_assets_with_options,
    register_managed_project_asset, register_managed_project_assets, register_project_asset,
    rename_project_asset, rename_project_asset_journaled, set_project_asset_labels,
    ManagedProjectAssetOutput, ProjectAssetRefreshMode, ProjectAssetRefreshOptions,
    ProjectAssetRefreshOutcome,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedProjectInfo {
    pub name: String,
    pub project_dir: PathBuf,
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
#[cfg(feature = "editor-package-acacia-animation")]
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
#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_SCHEMA_V1: &str = "acacia.timeline.v1";

/// Create an empty timeline asset at `assets/timelines/<name>.acaciadata`.
///
/// The document is a typed data asset: a `type = "Timeline"` header followed by
/// the timeline document fields (`schema` + `duration` plus explicit empty
/// `bindings` / `tracks` / `markers` / `groups` arrays) at the top level, the
/// shape consumed by `TimelineTomlText.LoadAsset`. The `schema` key is required
/// by the runtime loader; the empty arrays give the timeline editor stable
/// top-level collections to populate.
#[cfg(feature = "editor-package-acacia-timeline")]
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

#[cfg(test)]
#[path = "project/tests.rs"]
mod tests;
