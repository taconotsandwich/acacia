use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_engine_packages::{
    EditorPackageBuildManifest, EnginePackageDomain, EnginePackageKind, catalog, enabled_platform_build_targets,
    resolve_engine_packages,
};
use acacia_project::manifest::ProjectManifest;
use acacia_project::scaffold::{PackageScaffoldOptions, ScaffoldOptions};

use crate::LauncherError;
use crate::config::{LauncherConfig, ProjectRecord};
use crate::launch::apply_editor_manifest_support;
use crate::store::LauncherStore;

pub mod checks;

use checks::ProjectCheck;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub name: String,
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
    /// The engine version `acacia.toml` names, when it loads.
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
    acacia_project::manifest::default_projects_root(dirs::home_dir().as_deref())
}

pub fn expand_user_path(path: &Path) -> Result<PathBuf, LauncherError> {
    acacia_project::manifest::expand_user_path(path, dirs::home_dir().as_deref()).ok_or(LauncherError::MissingUserHome)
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
    config.project_root = root;
    store.save_config(config)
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
            if !excluded.contains(path.as_path()) && path.is_dir() && path.join("acacia.toml").exists() {
                paths.entry(path).or_insert(None);
            }
        }
    }
    for record in &config.known_projects {
        paths.entry(record.path.clone()).or_insert(record.last_opened_unix);
    }
    for record in &config.recent_projects {
        paths
            .entry(record.path.clone())
            .and_modify(|last| {
                if last.is_none() {
                    *last = record.last_opened_unix;
                }
            })
            .or_insert(record.last_opened_unix);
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
            let resolved = match manifest.resolve_engine_packages() {
                Ok(resolved) => resolved,
                Err(err) => {
                    return ProjectInfo {
                        name: manifest.project.name,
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

pub fn create_project_with_git(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    name: &str,
    engine_packages: &[String],
    skip_git_init: bool,
) -> Result<ProjectInfo, LauncherError> {
    let slug = slug_from_project_name(name)?;
    fs::create_dir_all(&config.project_root)?;
    let project_dir = config.project_root.join(&slug);
    if project_dir.exists() {
        return Err(LauncherError::ProjectAlreadyExists(project_dir.display().to_string()));
    }

    acacia_project::scaffold::create_project_with_packages(
        &project_dir,
        &slug,
        PackageScaffoldOptions {
            force: false,
            engine_packages: engine_packages.to_vec(),
            skip_git_init,
            engine_paths: None,
        },
    )
    .map_err(|err| LauncherError::ProjectCreate(err.to_string()))?;

    clear_excluded_project(config, &project_dir);
    add_known_project(config, project_dir.clone());
    mark_recent(config, project_dir.clone());
    store.save_config(config)?;
    Ok(project_info(config, project_dir, Some(now_unix())))
}

pub fn create_project_from_template(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    name: &str,
    template_id: &str,
    skip_git_init: bool,
) -> Result<ProjectInfo, LauncherError> {
    let slug = slug_from_project_name(name)?;
    fs::create_dir_all(&config.project_root)?;
    let project_dir = config.project_root.join(&slug);
    if project_dir.exists() {
        return Err(LauncherError::ProjectAlreadyExists(project_dir.display().to_string()));
    }

    acacia_project::scaffold::create_project(
        &project_dir,
        &slug,
        ScaffoldOptions {
            template_id: template_id.to_string(),
            skip_git_init,
            engine_paths: None,
            ..Default::default()
        },
    )
    .map_err(|err| LauncherError::ProjectCreate(err.to_string()))?;

    clear_excluded_project(config, &project_dir);
    add_known_project(config, project_dir.clone());
    mark_recent(config, project_dir.clone());
    store.save_config(config)?;
    Ok(project_info(config, project_dir, Some(now_unix())))
}

pub fn slug_from_project_name(name: &str) -> Result<String, LauncherError> {
    let name = name.trim();
    acacia_project::manifest::validate_project_name(name)?;
    Ok(name.to_string())
}

pub fn register_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<ProjectInfo, LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    if !path.exists() {
        return Err(LauncherError::ProjectNotFound(path.display().to_string()));
    }
    ProjectManifest::load(&path)?;
    clear_excluded_project(config, &path);
    add_known_project(config, path.clone());
    store.save_config(config)?;
    Ok(project_info(config, path, None))
}

pub fn reveal_project(path: impl AsRef<Path>) -> Result<(), LauncherError> {
    opener::reveal(path.as_ref()).map_err(|err| LauncherError::RevealFailed(err.to_string()))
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
    acacia_project::scaffold::bundled_template_preset_pairs()
        .map_err(|err| LauncherError::ProjectCreate(err.to_string()))
}

/// The explicit default in the canonical sample catalog.
pub fn default_template_id() -> Result<String, LauncherError> {
    acacia_project::scaffold::default_template_id().map_err(|err| LauncherError::ProjectCreate(err.to_string()))
}

/// Resolve a named template to the package list in its canonical sample.
pub fn packages_for_template(id: &str) -> Result<Vec<String>, LauncherError> {
    acacia_project::scaffold::template_project_packages(id).map_err(|err| LauncherError::ProjectCreate(err.to_string()))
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

fn add_known_project(config: &mut LauncherConfig, path: PathBuf) {
    if !config.known_projects.iter().any(|record| record.path == path) {
        config.known_projects.push(ProjectRecord {
            path,
            last_opened_unix: None,
        });
    }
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

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;
