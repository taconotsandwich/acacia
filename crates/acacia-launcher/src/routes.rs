//! The answers to the `Acacia.Launcher` routes, read from and written to a
//! [`LauncherStore`], so that any program that holds one can serve them.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use acacia_core::GraphicsBackendPreference;
use acacia_editor_protocol::routes::LauncherRoute;
use acacia_editor_protocol::{
    EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use acacia_pkg::error::PkgError;
use acacia_project::manifest::ProjectManifest;
use serde_json::json;

use crate::LauncherError;
use crate::config::{LauncherConfig, set_graphics_backend};
use crate::launch::current_program;
use crate::launch::headless::HeadlessOptions;
use crate::launch::start::{StartedEditor, StartingEditor};
use crate::project::checks::ProjectCheck;
use crate::project::{
    NewProject, ProjectInfo, ProjectStart, clear_recent_projects, create_package, create_project, default_template_id,
    listed_path, project_folder, project_info, prune_recent_projects, register_project, rename_project, scan_projects,
    set_package_root, set_project_root,
};
use crate::sessions::{ensure_closed, unregister_project};
use crate::store::LauncherStore;
use crate::time::iso_8601;

/// Answer `request` for `route`. The caller has matched the two and checked
/// the shape of the arguments against the route's spec. A start of an editor is
/// answered once that is ready, or once setting `stop` has stopped that editor;
/// a caller with other work follows the [`start_editor`] of its own instead.
pub fn dispatch(
    store: &LauncherStore,
    route: LauncherRoute,
    request: &EditorHostRequest,
    stop: &AtomicBool,
) -> EditorHostResponse {
    let fields = &request.arguments;
    let answer = match route {
        LauncherRoute::LauncherLauncherRecentProjects => list(store, fields),
        LauncherRoute::LauncherLauncherCreateProject => create(store, fields),
        LauncherRoute::LauncherPackagesCreate => make_package(store, fields),
        LauncherRoute::LauncherLauncherRegisterExistingProject => register(store, fields),
        LauncherRoute::LauncherLauncherRemoveRecentProject => remove(store, fields),
        LauncherRoute::LauncherLauncherRenameProject => rename(store, fields),
        LauncherRoute::LauncherLauncherClearRecentProjects => clear_recent(store, fields),
        LauncherRoute::LauncherLauncherValidateProjectPath => check(store, fields),
        LauncherRoute::LauncherLauncherSettings => settings(store),
        LauncherRoute::LauncherLauncherSetSettings => set_settings(store, fields),
        LauncherRoute::LauncherLauncherStartEditor => current_program()
            .map_err(EditorHostError::from)
            .and_then(|program| start_to_ready(store, &program, fields, stop)),
        LauncherRoute::LauncherFocus => Err(EditorHostError {
            kind: EditorHostErrorKind::HostFailure,
            message: format!("'{}' is answered by the open launcher app.", request.api),
        }),
    };
    match answer {
        Ok(value) => EditorHostResponse::success(value),
        Err(error) => EditorHostResponse::error(error.kind, error.message),
    }
}

/// Every listed project or, as asked, only the recent ones, the one opened last
/// first. A project that is no longer recent keeps when it was last opened.
fn list(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let recent_only = optional(fields, "recentOnly", "a bool", EditorHostValue::as_bool)?.unwrap_or(false);
    let config = store.load_config()?.config;
    let mut projects = scan_projects(&config);
    if recent_only {
        projects.retain(|project| config.recent_projects.iter().any(|record| record.path == project.path));
    }
    projects.sort_by_key(|project| Reverse(project.last_opened_unix));
    Ok(Some(EditorHostValue::List(
        projects.iter().map(project_value).collect(),
    )))
}

fn create(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let mut config = store.load_config()?.config;
    let new = new_project(&config, fields)?;
    let project = create_project(store, &mut config, &new)?;
    Ok(Some(project_value(&project)))
}

/// The project the arguments of `Create` describe: in the folder `path`, or
/// called `options.name` in the folder `options.location`, for which the
/// project root stands in.
fn new_project(
    config: &LauncherConfig,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<NewProject, EditorHostError> {
    let none = BTreeMap::new();
    let options = options(fields, &["name", "location", "templateId", "packages", "skipGitInit"])?.unwrap_or(&none);
    let name = optional(options, "name", "a string", EditorHostValue::as_str)?;
    let location = optional(options, "location", "a string", EditorHostValue::as_str)?;
    let template = optional(options, "templateId", "a string", EditorHostValue::as_str)?;
    let packages = optional(options, "packages", "a list of strings", strings)?;
    let start = match (template, packages) {
        (Some(_), Some(_)) => {
            return Err(invalid("'options' takes either 'templateId' or 'packages'."));
        }
        (None, Some(packages)) => ProjectStart::Packages(packages),
        (Some(template), None) => ProjectStart::Template(template.to_owned()),
        (None, None) => ProjectStart::Template(default_template_id()?),
    };
    let new = match (optional(fields, "path", "a string", EditorHostValue::as_str)?, name) {
        (Some(path), None) if location.is_none() => NewProject::at(path, start),
        (None, Some(name)) => NewProject {
            // Joined to the location, a name with a separator in it would
            // leave only its last part to be checked.
            name: name.to_owned(),
            ..NewProject::at(
                location.map_or(config.project_root.as_path(), Path::new).join(name),
                start,
            )
        },
        _ => {
            return Err(invalid(
                "A new project takes either 'path', or 'name' and a 'location' in 'options'.",
            ));
        }
    };
    Ok(NewProject {
        skip_git_init: optional(options, "skipGitInit", "a bool", EditorHostValue::as_bool)?.unwrap_or(false),
        ..new
    })
}

/// Create the package the arguments of `Packages.Create` describe, and answer
/// its name and folder.
fn make_package(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let config = store.load_config()?.config;
    let (dir, name) = new_package(&config, fields)?;
    let folder = create_package(&dir, &name)?;
    Ok(Some(EditorHostValue::from_json(json!({
        "name": name,
        "path": folder.display().to_string(),
    }))))
}

/// The folder and name of the package the arguments of `Packages.Create`
/// describe: the folder `path`, which names it, or `options.name` in the
/// folder `options.location`, for which the package root stands in.
fn new_package(
    config: &LauncherConfig,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<(PathBuf, String), EditorHostError> {
    let none = BTreeMap::new();
    let options = options(fields, &["name", "location"])?.unwrap_or(&none);
    let name = optional(options, "name", "a string", EditorHostValue::as_str)?;
    let location = optional(options, "location", "a string", EditorHostValue::as_str)?;
    match (optional(fields, "path", "a string", EditorHostValue::as_str)?, name) {
        (Some(path), None) if location.is_none() => {
            let dir = PathBuf::from(path);
            let name = dir
                .file_name()
                .unwrap_or(dir.as_os_str())
                .to_string_lossy()
                .into_owned();
            Ok((dir, name))
        }
        // Joined to the location, a name with a separator in it would leave
        // only its last part to be checked.
        (None, Some(name)) => Ok((
            location.map_or(config.package_root.as_path(), Path::new).join(name),
            name.to_owned(),
        )),
        _ => Err(invalid(
            "A new package takes either 'path', or 'name' and a 'location' in 'options'.",
        )),
    }
}

fn register(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let path = required_path(fields, "path")?;
    let project = register_project(store, &mut store.load_config()?.config, path)?;
    Ok(Some(project_value(&project)))
}

fn remove(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let path = required_path(fields, "path")?;
    let mut config = store.load_config()?.config;
    let listed = listed_path(&config, project_folder(&path)?);
    if !scan_projects(&config).iter().any(|project| project.path == listed) {
        return Err(LauncherError::ProjectNotListed(listed.display().to_string()).into());
    }
    unregister_project(store, &mut config, listed)?;
    Ok(None)
}

fn rename(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let path = required_path(fields, "path")?;
    let name =
        optional(fields, "name", "a string", EditorHostValue::as_str)?.ok_or_else(|| invalid("'name' is required."))?;
    let mut config = store.load_config()?.config;
    let result = rename_project(store, &mut config, &path, name)?;
    Ok(Some(EditorHostValue::from_json(json!({
        "oldName": result.old_name,
        "newName": result.new_name,
        "manifestPath": result.new_manifest.display().to_string(),
        "saveName": result.save_name,
        "saveNameWritten": result.save_name_written,
    }))))
}

fn clear_recent(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let missing_only = optional(fields, "missingOnly", "a bool", EditorHostValue::as_bool)?.unwrap_or(false);
    let mut config = store.load_config()?.config;
    if missing_only {
        prune_recent_projects(store, &mut config)?;
    } else {
        clear_recent_projects(store, &mut config)?;
    }
    Ok(None)
}

/// What the launcher makes of the folder at `path`, listed or not.
fn check(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let path = required_path(fields, "path")?;
    let config = store.load_config()?.config;
    let project = project_info(&config, listed_path(&config, project_folder(&path)?), None);
    let checks: Vec<_> = project.checks.iter().map(check_value).collect();
    Ok(Some(EditorHostValue::from_json(json!({
        "kind": status_kind(&project),
        "name": project.name,
        "engineVersion": project.engine_version.unwrap_or_default(),
        "message": project.status,
        "checks": checks,
    }))))
}

fn settings(store: &LauncherStore) -> Result<Option<EditorHostValue>, EditorHostError> {
    let config = store.load_config()?.config;
    Ok(Some(EditorHostValue::from_json(json!({
        "projectRoot": config.project_root.display().to_string(),
        "packageRoot": config.package_root.display().to_string(),
        "graphicsBackend": config.graphics_backend.name(),
    }))))
}

fn set_settings(
    store: &LauncherStore,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let project_root = optional(fields, "projectRoot", "a string", EditorHostValue::as_str)?;
    let package_root = optional(fields, "packageRoot", "a string", EditorHostValue::as_str)?;
    let backend = optional(fields, "graphicsBackend", "'native' or 'wgpu'", graphics_backend)?;
    if project_root.is_none() && package_root.is_none() && backend.is_none() {
        return Err(invalid(
            "Pass at least one of 'projectRoot', 'packageRoot' and 'graphicsBackend'.",
        ));
    }
    let mut config = store.load_config()?.config;
    if let Some(root) = project_root {
        set_project_root(store, &mut config, root)?;
    }
    if let Some(root) = package_root {
        set_package_root(store, &mut config, root)?;
    }
    if let Some(backend) = backend {
        set_graphics_backend(store, &mut config, backend)?;
    }
    Ok(None)
}

/// Start the editor `request` asks `Acacia.Launcher.Editor.Start` for, one that
/// ships with the running program.
pub fn start_editor(store: &LauncherStore, request: &EditorHostRequest) -> Result<StartingEditor, EditorHostError> {
    start_editor_beside(store, &current_program()?, &request.arguments)
}

fn start_editor_beside(
    store: &LauncherStore,
    program: &Path,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<StartingEditor, EditorHostError> {
    let project = required_path(fields, "project")?;
    let headless = optional(fields, "headless", "a bool", EditorHostValue::as_bool)?.unwrap_or(false);
    let idle_timeout = optional(
        fields,
        "idleTimeoutSeconds",
        "a whole number of seconds",
        EditorHostValue::as_u64,
    )?;
    if idle_timeout.is_some() && !headless {
        return Err(invalid(
            "'idleTimeoutSeconds' takes a headless editor. A windowed one stays until it is closed.",
        ));
    }
    let mut config = store.load_config()?.config;
    let project = listed_path(&config, project_folder(&project)?);
    if !project.is_dir() {
        return Err(LauncherError::ProjectNotFound(project.display().to_string()).into());
    }
    // An editor makes its folder in whatever it is started on.
    ProjectManifest::load(&project).map_err(LauncherError::from)?;
    if !headless {
        return Ok(StartingEditor::windowed(store, &mut config, program, project)?);
    }
    ensure_closed(&config, &project)?;
    let options = HeadlessOptions {
        socket: None,
        idle_timeout: idle_timeout.map(Duration::from_secs),
    };
    Ok(StartingEditor::headless(program, project, &options)?)
}

fn start_to_ready(
    store: &LauncherStore,
    program: &Path,
    fields: &BTreeMap<String, EditorHostValue>,
    stop: &AtomicBool,
) -> Result<Option<EditorHostValue>, EditorHostError> {
    let started = start_editor_beside(store, program, fields)?.follow(stop, &|_, _| {})?;
    Ok(Some(started_editor_value(&started)))
}

/// `started` as the result of `Acacia.Launcher.Editor.Start`.
pub fn started_editor_value(started: &StartedEditor) -> EditorHostValue {
    let endpoint = started.record.endpoint.as_ref();
    EditorHostValue::from_json(json!({
        "project": started.project.display().to_string(),
        "pid": started.record.pid,
        "mode": started.record.mode.as_str(),
        "session": endpoint.map(|endpoint| &endpoint.session),
        "socket": endpoint.map(|endpoint| endpoint.socket.display().to_string()),
    }))
}

/// `project` as the routes answer it.
pub fn project_value(project: &ProjectInfo) -> EditorHostValue {
    EditorHostValue::from_json(json!({
        "path": project.path.display().to_string(),
        "name": project.name,
        "engineVersion": project.engine_version.as_deref().unwrap_or_default(),
        "lastOpened": project.last_opened_unix.map(iso_8601),
        "status": status_kind(project),
    }))
}

fn check_value(check: &ProjectCheck) -> serde_json::Value {
    json!({
        "title": check.title(),
        "detail": check.detail(),
        "blocksOpen": check.blocks_open(),
    })
}

/// How the routes name what is wrong with a project, if anything is.
fn status_kind(project: &ProjectInfo) -> &'static str {
    if project.valid {
        "Valid"
    } else if project.missing {
        "DirectoryMissing"
    } else if matches!(
        acacia_project::manifest::find_project_manifest(&project.path),
        Err(acacia_project::manifest::ManifestError::NotFound(_))
    ) {
        "ManifestMissing"
    } else {
        "ManifestInvalid"
    }
}

fn required_path(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Result<PathBuf, EditorHostError> {
    optional(fields, name, "a string", EditorHostValue::as_str)?
        .map(PathBuf::from)
        .ok_or_else(|| invalid(format!("'{name}' is required.")))
}

/// The value of `name` in `fields` as `read` reads it, or `None` when it is
/// left out or null. `expected` says what `read` takes.
fn optional<'a, T>(
    fields: &'a BTreeMap<String, EditorHostValue>,
    name: &str,
    expected: &str,
    read: impl FnOnce(&'a EditorHostValue) -> Option<T>,
) -> Result<Option<T>, EditorHostError> {
    match fields.get(name) {
        None | Some(EditorHostValue::Null) => Ok(None),
        Some(value) => match read(value) {
            Some(value) => Ok(Some(value)),
            None => Err(invalid(format!("'{name}' must be {expected}."))),
        },
    }
}

/// The `options` object in `fields`, when there is one. A key other than
/// those in `known` is refused, so a misspelt option is never ignored.
fn options<'a>(
    fields: &'a BTreeMap<String, EditorHostValue>,
    known: &[&str],
) -> Result<Option<&'a BTreeMap<String, EditorHostValue>>, EditorHostError> {
    let options = optional(fields, "options", "an object", object)?;
    if let Some(unknown) = options
        .into_iter()
        .flat_map(BTreeMap::keys)
        .find(|key| !known.contains(&key.as_str()))
    {
        return Err(invalid(format!(
            "'options' has no '{unknown}'. It takes {}.",
            known.join(", ")
        )));
    }
    Ok(options)
}

fn object(value: &EditorHostValue) -> Option<&BTreeMap<String, EditorHostValue>> {
    match value {
        EditorHostValue::Object(fields) => Some(fields),
        _ => None,
    }
}

fn strings(value: &EditorHostValue) -> Option<Vec<String>> {
    match value {
        EditorHostValue::List(values) => values.iter().map(|value| value.as_str().map(str::to_owned)).collect(),
        _ => None,
    }
}

fn graphics_backend(value: &EditorHostValue) -> Option<GraphicsBackendPreference> {
    let name = value.as_str()?;
    GraphicsBackendPreference::ALL
        .into_iter()
        .find(|backend| backend.name() == name)
}

fn invalid(message: impl Into<String>) -> EditorHostError {
    EditorHostError {
        kind: EditorHostErrorKind::InvalidArguments,
        message: message.into(),
    }
}

impl From<LauncherError> for EditorHostError {
    fn from(error: LauncherError) -> Self {
        let kind = match &error {
            LauncherError::EmptyProjectRoot
            | LauncherError::EmptyPackageRoot
            | LauncherError::InvalidProjectName(_)
            | LauncherError::InvalidProjectPath(_)
            | LauncherError::InvalidPackagePath(_)
            | LauncherError::PackageCreate(PkgError::InvalidPackageName { .. }) => EditorHostErrorKind::Validation,
            LauncherError::NoProjectSelected
            | LauncherError::ProjectNotListed(_)
            | LauncherError::ProjectRemovalUnavailable
            | LauncherError::ProjectInUse { .. }
            | LauncherError::SocketExists(_)
            | LauncherError::StartCancelled => EditorHostErrorKind::State,
            LauncherError::ProjectAlreadyExists(_)
            | LauncherError::PackageCreate(PkgError::DirectoryExists { .. })
            | LauncherError::ProjectNotFound(_)
            | LauncherError::ProjectCreate(_)
            | LauncherError::ProjectNotOpened(_)
            | LauncherError::Manifest(_)
            | LauncherError::EnginePackages(_)
            | LauncherError::UnsupportedEditorPackages { .. } => EditorHostErrorKind::Project,
            LauncherError::ConfigIO(_)
            | LauncherError::PackageCreate(PkgError::IO(_))
            | LauncherError::EditorLock { .. }
            | LauncherError::StartupDir { .. }
            | LauncherError::LaunchLog { .. }
            | LauncherError::EditorPackageManifestRead { .. } => EditorHostErrorKind::IO,
            LauncherError::EditorNotFound(_)
            | LauncherError::EditorSpawn { .. }
            | LauncherError::EditorExited { .. }
            | LauncherError::TrashFailed(_)
            | LauncherError::RevealFailed(_) => EditorHostErrorKind::ExternalTool,
            LauncherError::MissingUserHome
            | LauncherError::Paths(_)
            | LauncherError::StartNotFollowed(_)
            | LauncherError::ConfigDeserialize(_)
            | LauncherError::ConfigSerialize(_)
            | LauncherError::EditorPackageManifestParse { .. }
            // `create_package` fails only in the ways above.
            | LauncherError::PackageCreate(_) => EditorHostErrorKind::HostFailure,
        };
        Self {
            kind,
            message: error.to_string(),
        }
    }
}

#[cfg(test)]
#[path = "tests/routes.rs"]
mod tests;
