use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use acacia_engine_packages::{
    EditorPackageBuildManifest, EnginePackageDomain, EnginePackageKind, catalog, enabled_platform_build_targets,
    resolve_engine_packages,
};
use acacia_project::manifest::{
    ProjectDirectoryStatus, ProjectManifest, normalize_project_dir_input, validate_project_directory,
    validate_project_name,
};
use acacia_project::scaffold::{self, PackageScaffoldOptions, ProjectError, ScaffoldOptions};

use crate::LauncherError;
use crate::config::{LauncherConfig, ProjectRecord};
use crate::launch::apply_editor_manifest_support;
use crate::sessions::ensure_closed;
use crate::store::LauncherStore;
use crate::time::now_unix;

pub mod checks;

use checks::ProjectCheck;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub name: String,
    /// Save-data key (`[project].save_name`, or `name` when absent) when the
    /// manifest loads; `None` when the folder is missing or the manifest fails
    /// to parse.
    pub save_name: Option<String>,
    pub path: PathBuf,
    pub valid: bool,
    pub external: bool,
    /// The project's folder is gone from disk. Distinct from `!valid`, which
    /// also covers a folder that exists but has an unreadable/unsupported
    /// manifest. Drives whether the launcher offers "Move to Trash" and
    /// "Locate…", since a missing folder cannot be opened, revealed, or moved
    /// to Trash.
    pub missing: bool,
    pub status: String,
    /// The engine version `<name>.acaprj` names, when it loads.
    pub engine_version: Option<String>,
    /// What the inspector reports about the project; a check that blocks
    /// opening it also leaves `valid` false.
    pub checks: Vec<ProjectCheck>,
    pub requested_engine_packages: Vec<String>,
    pub engine_packages: Vec<String>,
    pub platform_targets: Vec<String>,
    pub last_opened_unix: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPackageInfo {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub domain: String,
    pub supported: bool,
    pub requested: bool,
    pub enabled: bool,
    pub editable: bool,
}

pub fn default_project_root() -> PathBuf {
    acacia_project::manifest::default_projects_root(acacia_paths::home_dir().as_deref())
}

pub fn default_package_root() -> PathBuf {
    acacia_project::manifest::default_packages_root(acacia_paths::home_dir().as_deref())
}

pub fn expand_user_path(path: &Path) -> Result<PathBuf, LauncherError> {
    acacia_project::manifest::expand_user_path(path, acacia_paths::home_dir().as_deref())
        .ok_or(LauncherError::MissingUserHome)
}

pub fn set_project_root(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<(), LauncherError> {
    let root = expand_user_path(path.as_ref())?;
    if root.as_os_str().is_empty() {
        return Err(LauncherError::EmptyProjectRoot);
    }
    fs::create_dir_all(&root)?;
    store.reload(config)?;
    config.project_root = root;
    store.save_config(config)
}

/// Make `path` the folder new packages go in, creating it when it is missing.
pub fn set_package_root(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<(), LauncherError> {
    let root = expand_user_path(path.as_ref())?;
    if root.as_os_str().is_empty() {
        return Err(LauncherError::EmptyPackageRoot);
    }
    fs::create_dir_all(&root)?;
    store.reload(config)?;
    config.package_root = root;
    store.save_config(config)
}

/// Create the package `name` in the folder `dir`, which must not exist yet,
/// and answer that folder, made absolute.
pub fn create_package(dir: &Path, name: &str) -> Result<PathBuf, LauncherError> {
    let folder = std::path::absolute(expand_user_path(dir)?)
        .map_err(|_| LauncherError::InvalidPackagePath(dir.display().to_string()))?;
    acacia_pkg::scaffold::create_package(&folder, name, &scaffold::pinned_project_global_json())?;
    Ok(folder)
}

pub fn scan_projects(config: &LauncherConfig) -> Vec<ProjectInfo> {
    scan_projects_with_editor_manifest(config, None)
}

pub fn scan_projects_with_editor_manifest(
    config: &LauncherConfig,
    editor_manifest: Option<&EditorPackageBuildManifest>,
) -> Vec<ProjectInfo> {
    let excluded: BTreeSet<&Path> = config.excluded_projects.iter().map(PathBuf::as_path).collect();
    let mut paths = BTreeMap::<PathBuf, Option<u64>>::new();
    if let Ok(entries) = fs::read_dir(&config.project_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !excluded.contains(path.as_path()) && path.is_dir() && has_project_manifest_or_legacy(&path) {
                paths.entry(path).or_insert(None);
            }
        }
    }
    for record in config.known_projects.iter().chain(&config.recent_projects) {
        let last_opened = paths.entry(record.path.clone()).or_default();
        *last_opened = last_opened.or(record.last_opened_unix);
    }

    paths
        .into_iter()
        .map(|(path, last_opened_unix)| {
            let mut project =
                apply_editor_manifest_support(project_info(config, path, last_opened_unix), editor_manifest);
            project.checks.extend(
                editor_manifest.and_then(|manifest| checks::editor_support(manifest, &project.engine_packages)),
            );
            project
        })
        .collect()
}

pub(crate) fn project_info(config: &LauncherConfig, path: PathBuf, last_opened_unix: Option<u64>) -> ProjectInfo {
    let external = !path.starts_with(&config.project_root);
    if !path.exists() {
        return ProjectInfo {
            name: path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Missing Project")
                .to_string(),
            save_name: None,
            path,
            valid: false,
            external,
            missing: true,
            status: "Missing folder".to_string(),
            engine_version: None,
            checks: vec![ProjectCheck::FolderMissing],
            requested_engine_packages: Vec::new(),
            engine_packages: Vec::new(),
            platform_targets: Vec::new(),
            last_opened_unix,
        };
    }

    match ProjectManifest::load(&path) {
        Ok(manifest) => {
            let save_name = Some(manifest.project.effective_save_name().to_owned());
            let resolved = match manifest.resolve_engine_packages() {
                Ok(resolved) => resolved,
                Err(err) => {
                    return ProjectInfo {
                        name: manifest.project.name,
                        save_name,
                        path,
                        valid: false,
                        external,
                        missing: false,
                        status: err.to_string(),
                        checks: vec![checks::manifest_error(&err)],
                        engine_version: Some(manifest.engine.version),
                        requested_engine_packages: manifest.engine.packages.enabled.clone(),
                        engine_packages: Vec::new(),
                        platform_targets: Vec::new(),
                        last_opened_unix,
                    };
                }
            };
            let platform_targets: Vec<_> = enabled_platform_build_targets(&resolved)
                .into_iter()
                .map(|target| target.label.to_string())
                .collect();
            let checks = checks::manifest_checks(
                &manifest.engine.version,
                acacia_engine_identity::ENGINE_VERSION,
                &platform_targets,
            );
            ProjectInfo {
                name: manifest.project.name,
                save_name,
                path,
                valid: true,
                external,
                missing: false,
                status: "Ready".to_string(),
                engine_version: Some(manifest.engine.version),
                checks,
                requested_engine_packages: manifest.engine.packages.enabled.clone(),
                engine_packages: resolved.enabled().to_vec(),
                platform_targets,
                last_opened_unix,
            }
        }
        Err(err) => ProjectInfo {
            name: path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Invalid Project")
                .to_string(),
            save_name: None,
            path,
            valid: false,
            external,
            missing: false,
            status: err.to_string(),
            engine_version: None,
            checks: vec![checks::manifest_error(&err)],
            requested_engine_packages: Vec::new(),
            engine_packages: Vec::new(),
            platform_targets: Vec::new(),
            last_opened_unix,
        },
    }
}

/// A project to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    pub name: String,
    /// The project's own folder, which creating it makes.
    pub dir: PathBuf,
    pub start: ProjectStart,
    /// Replace a folder already at `dir`.
    pub force: bool,
    /// Leave the project without a git repository.
    pub skip_git_init: bool,
}

impl NewProject {
    /// The project to create in the folder `dir`, which names it.
    pub fn at(dir: impl Into<PathBuf>, start: ProjectStart) -> Self {
        let dir = dir.into();
        let name = dir.file_name().unwrap_or(dir.as_os_str());
        Self {
            name: name.to_string_lossy().into_owned(),
            dir,
            start,
            force: false,
            skip_git_init: false,
        }
    }
}

/// What a new project starts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectStart {
    /// A copy of the bundled template with this id, as it ships.
    Template(String),
    /// These engine packages, on the bundled template that fits them.
    Packages(Vec<String>),
}

/// Create `new` and put it on the list as the project opened last. A folder an
/// editor has open is never replaced.
pub fn create_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    new: &NewProject,
) -> Result<ProjectInfo, LauncherError> {
    validate_project_name(&new.name)?;
    store.reload(config)?;
    let dir = absolute_path(&new.dir)?;
    if new.force {
        ensure_closed(config, &listed_path(config, dir.clone()))?;
    }
    let scaffolded = match &new.start {
        ProjectStart::Template(id) => scaffold::create_project(
            &dir,
            &new.name,
            ScaffoldOptions {
                force: new.force,
                template_id: id.clone(),
                skip_git_init: new.skip_git_init,
            },
        ),
        ProjectStart::Packages(packages) => scaffold::create_project_with_packages(
            &dir,
            &new.name,
            PackageScaffoldOptions {
                force: new.force,
                engine_packages: packages.clone(),
                skip_git_init: new.skip_git_init,
            },
        ),
    };
    scaffolded.map_err(|error| match error {
        ProjectError::DirectoryExists { path } => LauncherError::ProjectAlreadyExists(path.display().to_string()),
        error => error.into(),
    })?;
    // Scaffolding takes long enough for another program to save the files.
    store.reload(config)?;
    let path = listed_path(config, dir);
    clear_excluded_project(config, &path);
    mark_recent(config, path.clone());
    store.save_config(config)?;
    let last_opened_unix = last_opened(config, &path);
    Ok(project_info(config, path, last_opened_unix))
}

pub fn slug_from_project_name(name: &str) -> Result<String, LauncherError> {
    let name = name.trim();
    validate_project_name(name)?;
    Ok(name.to_string())
}

/// Put the project at `path` on the list.
pub fn register_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<ProjectInfo, LauncherError> {
    list_project(store, config, path.as_ref(), |config, path| {
        upsert_record(&mut config.known_projects, path, None);
    })
}

/// Rename a closed project by renaming its `<name>.acaprj` manifest without
/// renaming its directory. Refuses if an editor currently has the project open.
pub fn rename_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
    new_name: &str,
) -> Result<acacia_project::manifest::ProjectRenameResult, LauncherError> {
    validate_project_name(new_name)?;
    store.reload(config)?;
    let listed = listed_path(config, project_folder(path.as_ref())?);
    if !listed.exists() {
        return Err(LauncherError::ProjectNotFound(listed.display().to_string()));
    }
    ensure_closed(config, &listed)?;
    Ok(acacia_project::manifest::rename_project(&listed, new_name)?)
}

fn list_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: &Path,
    record: impl FnOnce(&mut LauncherConfig, PathBuf),
) -> Result<ProjectInfo, LauncherError> {
    store.reload(config)?;
    let path = listed_path(config, project_folder(path)?);
    if !path.exists() {
        return Err(LauncherError::ProjectNotFound(path.display().to_string()));
    }
    ProjectManifest::load(&path)?;
    clear_excluded_project(config, &path);
    record(config, path.clone());
    store.save_config(config)?;
    let last_opened_unix = last_opened(config, &path);
    Ok(project_info(config, path, last_opened_unix))
}

/// Drop the recent projects that would not open any more. They stay on the
/// list, which says what is wrong with each.
pub fn prune_recent_projects(store: &LauncherStore, config: &mut LauncherConfig) -> Result<(), LauncherError> {
    store.reload(config)?;
    config
        .recent_projects
        .retain(|record| validate_project_directory(&record.path) == ProjectDirectoryStatus::Valid);
    store.save_config(config)
}

/// Forget which projects were opened last. The list keeps every project.
pub fn clear_recent_projects(store: &LauncherStore, config: &mut LauncherConfig) -> Result<(), LauncherError> {
    store.reload(config)?;
    config.recent_projects.clear();
    store.save_config(config)
}

fn has_project_manifest_or_legacy(path: &Path) -> bool {
    matches!(
        acacia_project::manifest::find_project_manifest(path),
        Ok(_)
            | Err(acacia_project::manifest::ManifestError::MultipleManifests { .. }
                | acacia_project::manifest::ManifestError::LegacyManifestFound { .. })
    )
}

/// The folder of the project at `path`, which may name its `<name>.acaprj` manifest.
pub(crate) fn project_folder(path: &Path) -> Result<PathBuf, LauncherError> {
    let folder =
        normalize_project_dir_input(path).map_err(|_| LauncherError::InvalidProjectPath(path.display().to_string()))?;
    absolute_path(&folder)
}

fn absolute_path(path: &Path) -> Result<PathBuf, LauncherError> {
    std::path::absolute(expand_user_path(path)?)
        .map_err(|_| LauncherError::InvalidProjectPath(path.display().to_string()))
}

/// How the list spells the project folder at the absolute path `folder`. One
/// the list knows under another spelling keeps that one, and one inside the
/// project root is spelled from there as a scan spells it, so a folder reached
/// through a link is never listed twice.
pub(crate) fn listed_path(config: &LauncherConfig, folder: PathBuf) -> PathBuf {
    let recorded = || {
        let records = config.known_projects.iter().chain(&config.recent_projects);
        records.map(|record| &record.path).chain(&config.excluded_projects)
    };
    if recorded().any(|path| *path == folder) {
        return folder;
    }
    let real = real_path(&folder);
    if let Some(path) = recorded().find(|path| real_path(path) == real) {
        return path.clone();
    }
    match real.strip_prefix(real_path(&config.project_root)) {
        Ok(inside) if inside != Path::new("") => config.project_root.join(inside),
        _ if folder.components().any(|part| part == Component::ParentDir) => real,
        _ => folder,
    }
}

/// `path` with the links in the part of it that exists resolved.
fn real_path(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|_| match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => real_path(parent).join(name),
            _ => path.to_owned(),
        })
}

pub fn reveal_project(path: impl AsRef<Path>) -> Result<(), LauncherError> {
    opener::reveal(path.as_ref()).map_err(LauncherError::RevealFailed)
}

pub fn package_options_for_selection(
    selected_engine_packages: &[String],
) -> Result<Vec<ProjectPackageInfo>, LauncherError> {
    package_options_for_selection_with_editor_manifest(selected_engine_packages, None)
}

pub fn package_options_for_selection_with_editor_manifest(
    selected_engine_packages: &[String],
    editor_manifest: Option<&EditorPackageBuildManifest>,
) -> Result<Vec<ProjectPackageInfo>, LauncherError> {
    let resolved = resolve_engine_packages(selected_engine_packages.iter().map(String::as_str))?;
    let selected = selected_engine_packages.iter().cloned().collect::<BTreeSet<_>>();
    Ok(catalog()
        .iter()
        .filter(|spec| spec.domain != EnginePackageDomain::Editor)
        .map(|spec| ProjectPackageInfo {
            supported: editor_manifest
                .map(|manifest| manifest.enabled.iter().any(|package| package == spec.id))
                .unwrap_or(true),
            id: spec.id.to_string(),
            display_name: spec.display_name.to_string(),
            description: spec.description.to_string(),
            domain: package_domain_label(spec.domain).to_string(),
            requested: selected.contains(spec.id),
            enabled: resolved.contains(spec.id),
            editable: spec.kind == EnginePackageKind::Optional
                && editor_manifest
                    .map(|manifest| manifest.enabled.iter().any(|package| package == spec.id))
                    .unwrap_or(true),
        })
        .collect())
}

/// Launcher-facing named templates from the canonical sample catalog.
pub fn template_presets() -> Result<Vec<(String, String)>, LauncherError> {
    Ok(scaffold::bundled_template_preset_pairs()?)
}

/// The explicit default in the canonical sample catalog.
pub fn default_template_id() -> Result<String, LauncherError> {
    Ok(scaffold::default_template_id()?)
}

/// Resolve a named template to the package list in its canonical sample.
pub fn packages_for_template(id: &str) -> Result<Vec<String>, LauncherError> {
    Ok(scaffold::template_project_packages(id)?)
}

fn package_domain_label(domain: EnginePackageDomain) -> &'static str {
    match domain {
        EnginePackageDomain::Core => "Core",
        EnginePackageDomain::Editor => "Editor",
        EnginePackageDomain::Feature => "Feature",
        EnginePackageDomain::Tooling => "Tooling",
        EnginePackageDomain::BuildFoundation => "Build",
        EnginePackageDomain::Platform => "Platform",
    }
}

fn clear_excluded_project(config: &mut LauncherConfig, path: &Path) {
    config.excluded_projects.retain(|excluded| excluded != path);
}

/// When the project listed at `path` was last opened, if it was.
fn last_opened(config: &LauncherConfig, path: &Path) -> Option<u64> {
    let records = config.known_projects.iter().chain(&config.recent_projects);
    records
        .filter(|record| record.path == path)
        .find_map(|record| record.last_opened_unix)
}

pub(crate) fn mark_recent(config: &mut LauncherConfig, path: PathBuf) {
    let now = now_unix();
    upsert_record(&mut config.known_projects, path.clone(), Some(now));
    acacia_project::manifest::prepend_recent_unique(
        &mut config.recent_projects,
        ProjectRecord {
            path,
            last_opened_unix: Some(now),
        },
        20,
        |existing, inserted| existing.path == inserted.path,
    );
}

fn upsert_record(records: &mut Vec<ProjectRecord>, path: PathBuf, last_opened_unix: Option<u64>) {
    if let Some(record) = records.iter_mut().find(|record| record.path == path) {
        record.last_opened_unix = last_opened_unix.or(record.last_opened_unix);
    } else {
        records.push(ProjectRecord { path, last_opened_unix });
    }
}

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;
