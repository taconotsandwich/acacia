use std::path::{Path, PathBuf};

use acacia_editor_protocol::startup::{StartupEvent, StartupProgress, StartupStep};
use acacia_import::{
    EditorTargetHeal, EditorTargetImportReason, EditorTargetPreparationProgress, ImportBatchProgress,
    ProjectImportService,
};
use acacia_node::{NodeFile, read_node_file, write_node_file};
use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::state::{AssetLifecycleState, ConsoleLevel, EditorState, Node};

use super::{
    EditorProjectError, canonicalize_node_file_script_fields, existing_project_relative_file, load_asset_registry,
    load_native_script_behaviors, load_reference_editor_metadata, load_script_behavior_manifest,
    project_import_service_for_project, recover_interrupted_package_refresh, refresh_data_asset_type_names,
    report_descriptor_manifest_status, resolve_engine_paths, script_manifest_console_level,
    writable_project_relative_file, write_directory_build_props_if_available,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedProjectInfo {
    pub name: String,
    pub project_dir: PathBuf,
}

/// Whether an open should say that it had to import the editor's own target.
///
/// A scaffolded project inherits the sample's import store, which carries
/// manifests for a shipping target and none for the editor, so the heal fires
/// on every project ever created; reporting it there is noise nobody can act
/// on. On an open the user asked for it is the opposite -- it explains assets
/// that would otherwise have silently resolved to nothing.
enum HealDiagnostics {
    Report,
    Silent,
}

/// Open `path` into `state`. The import service starts `import_worker`, or the
/// worker beside the running tool when it is `None`.
pub fn open_project_into_state(
    state: &mut EditorState,
    path: impl AsRef<Path>,
    import_worker: Option<&Path>,
) -> Result<(LoadedProjectInfo, ProjectImportService), EditorProjectError> {
    open_project(state, path, import_worker, HealDiagnostics::Report, &|_| {})
}

/// [`open_project_into_state`], reporting the project, import and world steps
/// of an editor start to `progress` as it reaches them.
pub fn open_project_into_state_with_progress(
    state: &mut EditorState,
    path: impl AsRef<Path>,
    import_worker: Option<&Path>,
    progress: StartupProgress<'_>,
) -> Result<(LoadedProjectInfo, ProjectImportService), EditorProjectError> {
    open_project(state, path, import_worker, HealDiagnostics::Report, progress)
}

fn open_project(
    state: &mut EditorState,
    path: impl AsRef<Path>,
    import_worker: Option<&Path>,
    heal_diagnostics: HealDiagnostics,
    progress: StartupProgress<'_>,
) -> Result<(LoadedProjectInfo, ProjectImportService), EditorProjectError> {
    progress(StartupEvent::Step {
        step: StartupStep::Project,
        detail: String::new(),
    });
    let project_dir = normalize_project_dir(path.as_ref())?;
    recover_interrupted_package_refresh(&project_dir).map_err(EditorProjectError::PackageRefreshRecovery)?;
    let manifest = ProjectManifest::load(&project_dir)?;
    // `Directory.Build.props` carries absolute engine paths and the globs that
    // hand the Roslyn generators their descriptors, so it is a product of this
    // machine and this engine build rather than of the checkout. Rewrite it from
    // the current template here, so an IDE opened beside the editor compiles
    // against what is installed now and sees every generator input; without an
    // engine to point at it is left alone.
    write_directory_build_props_if_available(&project_dir)?;
    let import_service = project_import_service_for_project(&project_dir, import_worker)?;
    // Refresh the editor target before loading assets: a shipping-only import
    // has no editor manifest, and an existing one may use an older importer.
    let healed_editor_target = prepare_editor_target_reporting(&import_service, progress);
    let project_name = manifest.project.name.clone();
    progress(StartupEvent::Step {
        step: StartupStep::World,
        detail: manifest.build.startup_world.clone().unwrap_or_default(),
    });
    let loaded_world = load_startup_world(&project_dir, &manifest)?;
    let assets = load_asset_registry(&import_service, &project_dir)?;
    let script_behaviors = load_script_behavior_manifest(&project_dir).and_then(|(behaviors, descriptor_status)| {
        load_reference_editor_metadata(&project_dir).map(|metadata| (behaviors, descriptor_status, metadata))
    });
    let viewport_status = loaded_world
        .as_ref()
        .map(|world| format!("Loaded startup world: {}", world.node_file.header.name))
        .unwrap_or_else(|| "Project has no startup world.".to_string());

    state.set_project(
        manifest.project.name,
        project_dir.display().to_string(),
        viewport_status,
    );
    // Report refreshes after `set_project` so the reset does not erase them.
    // A first import is expected and needs no notice. An import failure leaves
    // the project open for repairs, with its diagnostic in the console.
    match healed_editor_target {
        Ok(EditorTargetHeal::AlreadyImported) | Ok(EditorTargetHeal::FirstImport { .. }) => {}
        Ok(EditorTargetHeal::ImportedForOtherTargetsOnly { imported }) => {
            if matches!(heal_diagnostics, HealDiagnostics::Report) {
                state.report_info(
                    format!(
                        "Imported {imported} asset{} for the editor; this project had only been \
                         imported for another target.",
                        if imported == 1 { "" } else { "s" }
                    ),
                    "assets",
                );
            }
        }
        Ok(EditorTargetHeal::FirstImportOnThisMachine { imported }) => {
            if matches!(heal_diagnostics, HealDiagnostics::Report) {
                state.report_info(
                    format!(
                        "Imported {imported} asset{} for this machine; a checkout tracks the \
                         asset map but never the imported files.",
                        if imported == 1 { "" } else { "s" }
                    ),
                    "assets",
                );
            }
        }
        Ok(EditorTargetHeal::RefreshedStale { imported }) => {
            if matches!(heal_diagnostics, HealDiagnostics::Report) && imported > 0 {
                state.report_info(
                    format!("Refreshed {imported} outdated asset imports for the editor."),
                    "assets",
                );
            }
        }
        Err(err) => state.report_warn(
            format!("Could not import this project for the editor target: {err}"),
            "assets",
        ),
    }
    if matches!(heal_diagnostics, HealDiagnostics::Report) {
        report_unimportable_assets(state, &import_service);
    }
    if let Some(world) = loaded_world {
        state.set_world_document(world.relative_path, &world.node_file.header);
        state.set_nodes(nodes_from_file(world.node_file));
    } else {
        state.set_nodes(Vec::new());
    }
    let project_has_scripts = assets.iter().any(|asset| {
        asset.kind == "acacia.asset.script" && asset.lifecycle_state != AssetLifecycleState::SourceMissing
    });
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    // Native (Rust) script behaviours load from their own manifest, independent of
    // the C# pipeline: a project may carry only Rust scripts, only C#, or both. A
    // load failure degrades to none plus a console note rather than blocking the
    // open (the C# scripts, if any, must still populate the inspector).
    let native_behaviors = match load_native_script_behaviors(&project_dir) {
        Ok(native) => native,
        Err(err) => {
            state.report_warn(err.to_string(), "scripting");
            Vec::new()
        }
    };
    let has_native_behaviors = !native_behaviors.is_empty();
    state.set_native_script_behaviors(native_behaviors);
    match script_behaviors {
        Ok((behaviors, descriptor_status, reference_metadata)) => {
            let has_behaviors = !behaviors.is_empty() || has_native_behaviors;
            state.set_reference_editor_metadata(reference_metadata);
            state.set_script_behavior_manifest(behaviors, None);
            state.validate_and_sweep_reference_graphs()?;
            // The behaviour manifest loaded, but its sibling descriptor manifest
            // (the script-field source of truth) may be missing or broken, which
            // leaves scripts field-less in the inspector. Tell the user once, with
            // the path and the remedy, rather than letting it be silent.
            report_descriptor_manifest_status(state, &descriptor_status, has_behaviors);
        }
        Err(err) => {
            // The C# manifest is unavailable or invalid. Rust scripts still
            // populate the attach list when present, so the inspector stays usable
            // and the picker is not flagged "unavailable"; only when there are none
            // do we keep that messaging. The C# situation is surfaced on the
            // console either way, at a level matching how actionable it is (a
            // never-built project is not a fault).
            let message = err.to_string();
            state.set_reference_editor_metadata(crate::state::SerializedReferenceEditorMetadata::from_field_map(
                &acacia_script_fields::field_map::FieldMapResource::new(),
            ));
            if has_native_behaviors {
                state.set_script_behavior_manifest(Vec::new(), None);
            } else {
                state.set_script_behavior_manifest(Vec::new(), Some(message.clone()));
            }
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
    Ok((
        LoadedProjectInfo {
            name: project_name,
            project_dir,
        },
        import_service,
    ))
}

/// Say once, on the console, which of this project's assets cannot be imported.
///
/// A registry entry may bind an importer that no package enabled in
/// `acacia.toml` provides. The open tolerates that rather than refusing the
/// project -- `acacia new` copies a sample tree verbatim, so a template can
/// hand the user such an asset before they have chosen a single package -- and
/// this line is then the only place the omission is visible: the asset is in
/// `assets/`, it is in the registry, and it will never import.
///
/// Warning, never error. The project opened, and the remedy is a manifest edit
/// only the user can decide to make.
fn report_unimportable_assets(state: &mut EditorState, import_service: &ProjectImportService) {
    // Name the same handful `acacia build`'s import step names, for the same
    // reason: a project can skip hundreds, and the console is not a report.
    const NAMED: usize = 3;

    // A service that cannot answer has already failed the registry load above,
    // which fails the open outright; there is nothing to add here.
    let Ok(skipped) = import_service.skipped_unbound_asset_paths() else {
        return;
    };
    if skipped.is_empty() {
        return;
    }
    let named = skipped
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let message = if skipped.len() == 1 {
        format!(
            "1 asset cannot be imported because its importer package is not enabled in \
             acacia.toml: {named}"
        )
    } else {
        format!(
            "{} assets cannot be imported because their importer packages are not enabled in \
             acacia.toml: {named}{}",
            skipped.len(),
            if skipped.len() > NAMED { ", ..." } else { "" }
        )
    };
    state.report_warn(message, "assets");
}

pub fn save_project_world_from_state(state: &mut EditorState) -> Result<(), EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }

    let Some(world_path) = state.world_document_path().map(str::to_string) else {
        return Err(EditorProjectError::NoStartupWorld);
    };
    let (_, world_file) = writable_project_relative_file(Path::new(state.project_path()), &world_path)?;
    state.validate_and_sweep_reference_graphs()?;
    let mut node_file = state.to_node_file()?;
    canonicalize_node_file_script_fields(Path::new(state.project_path()), &mut node_file)?;
    write_node_file(&world_file, &node_file)?;
    Ok(())
}

pub fn create_project_into_state(
    state: &mut EditorState,
    path: impl AsRef<Path>,
    template_id: Option<String>,
) -> Result<(LoadedProjectInfo, ProjectImportService), EditorProjectError> {
    let project_dir = project_dir_from_create_path(path.as_ref())?;
    let name = project_dir
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("acacia-project");

    let engine_paths = resolve_engine_paths();
    let template_id = match template_id {
        Some(id) => id,
        None => scaffold::default_template_id()?,
    };
    scaffold::create_project(
        &project_dir,
        name,
        scaffold::ScaffoldOptions {
            template_id,
            engine_paths: engine_paths.as_ref(),
            ..Default::default()
        },
    )?;
    open_project(state, project_dir, None, HealDiagnostics::Silent, &|_| {})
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

    // The import layer canonicalizes every project root it is handed
    // (`ProjectImportService::open`, `StoreLayout::resolve`) and then validates
    // import sources against that canonical asset root. The editor derives
    // those sources by joining this directory, so it has to hold the same form:
    // opening with `--project .` otherwise yields `./assets/...`, which the
    // importer rejects as not normalized within the asset root.
    project_dir
        .canonicalize()
        .map_err(|_| EditorProjectError::InvalidPath(path.display().to_string()))
}

/// A project being created does not exist yet, so its directory cannot be
/// canonicalized here. It does not need to be: [`create_project_into_state`]
/// scaffolds the directory and then hands the same path to
/// [`open_project_into_state`], which resolves it once the directory is real.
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
    let mut node_file = acacia_node::parse_node_file(&content)?;
    canonicalize_node_file_script_fields(project_dir, &mut node_file)?;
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
    let mut node_file = acacia_node::parse_node_file(&content)?;
    canonicalize_node_file_script_fields(project_dir, &mut node_file)?;
    Ok((world_path, node_file))
}

fn prepare_editor_target_reporting(
    service: &ProjectImportService,
    progress: StartupProgress<'_>,
) -> Result<EditorTargetHeal, EditorProjectError> {
    let mut done = 0;
    let mut total = None;
    let heal = service.prepare_editor_target_with_progress(|event| match event {
        EditorTargetPreparationProgress::Checking => {
            progress(import_step("checking for changed assets"));
        }
        EditorTargetPreparationProgress::Importing(reason) => {
            progress(import_step(match reason {
                EditorTargetImportReason::RefreshingChanged => "refreshing changed assets",
                EditorTargetImportReason::FirstImportOnThisMachine => "first import on this machine",
                EditorTargetImportReason::ImportedForOtherTargetsOnly => "first import for the editor",
                EditorTargetImportReason::FirstImport => "first import",
            }));
        }
        EditorTargetPreparationProgress::Batch(batch) => {
            let action = match batch {
                ImportBatchProgress::Planned { actions } => {
                    total = Some(actions.len() as u64);
                    return;
                }
                ImportBatchProgress::ActionStarted { action } => action,
                ImportBatchProgress::ActionCompleted {
                    action,
                    completed,
                    total: planned,
                    ..
                } => {
                    done = completed as u64;
                    total = Some(planned as u64);
                    action
                }
                _ => return,
            };
            progress(StartupEvent::Item {
                done,
                total,
                label: action.source_path,
            });
        }
    })?;
    Ok(heal)
}

fn import_step(detail: &str) -> StartupEvent {
    StartupEvent::Step {
        step: StartupStep::Import,
        detail: detail.to_owned(),
    }
}

fn nodes_from_file(node_file: NodeFile) -> Vec<Node> {
    node_file.nodes.into_iter().map(Node::from_node_data).collect()
}
