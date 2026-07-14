use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_engine_packages::{
    bundled_template_presets, catalog, editor_package_manifest_candidates_from_executable,
    enabled_platform_build_targets, resolve_engine_packages, template_project_packages,
    EditorPackageBuildManifest, EnginePackageDomain, EnginePackageKind,
};
use acacia_paths::AcaciaPaths;
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::scaffold::PackageScaffoldOptions;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
use objc2_app_kit::NSRunningApplication;
#[cfg(target_os = "macos")]
use objc2_foundation::{NSBundle, NSFileManager, NSURL};

#[derive(Debug, thiserror::Error)]
pub enum LauncherError {
    #[error("user home directory is unavailable")]
    MissingUserHome,

    #[error(transparent)]
    Paths(#[from] acacia_paths::AcaciaPathError),

    #[error("project root must not be empty")]
    EmptyProjectRoot,

    #[error("project name must contain at least one letter or number")]
    InvalidProjectName,

    #[error("project already exists at {0}")]
    ProjectAlreadyExists(String),

    #[error("project does not exist at {0}")]
    ProjectNotFound(String),

    #[error("project at {path} is open in editor process {pid}")]
    ProjectInUse { path: String, pid: u32 },

    #[error("editor executable was not found next to the launcher: {0}")]
    EditorNotFound(String),

    #[error("failed to read editor package manifest {path}: {source}")]
    EditorPackageManifestRead {
        path: String,
        source: std::io::Error,
    },

    #[error("failed to parse editor package manifest {path}: {source}")]
    EditorPackageManifestParse {
        path: String,
        source: serde_json::Error,
    },

    #[error("project requires packages unsupported by this editor build ({mode}): {missing}")]
    UnsupportedEditorPackages { mode: String, missing: String },

    #[error("failed to read/write launcher config: {0}")]
    ConfigIo(#[from] std::io::Error),

    #[error("failed to parse launcher config: {0}")]
    ConfigDeserialize(#[from] toml::de::Error),

    #[error("failed to serialize launcher config: {0}")]
    ConfigSerialize(#[from] toml::ser::Error),

    #[error("failed to create project: {0}")]
    ProjectCreate(String),

    #[error("failed to load project manifest: {0}")]
    Manifest(#[from] ManifestError),

    #[error("{0}")]
    EnginePackages(#[from] acacia_engine_packages::EnginePackageError),

    #[error("{0}")]
    EditorBuildProfile(#[from] acacia_engine_packages::EditorBuildProfileError),

    #[error("failed to move project to OS Trash: {0}")]
    TrashFailed(String),

    #[error("failed to reveal project: {0}")]
    RevealFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub path: PathBuf,
    #[serde(default)]
    pub last_opened_unix: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorSession {
    pub project_path: PathBuf,
    pub pid: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub project_root: PathBuf,
    pub known_projects: Vec<ProjectRecord>,
    pub recent_projects: Vec<ProjectRecord>,
    pub active_sessions: Vec<EditorSession>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            project_root: default_project_root(),
            known_projects: Vec::new(),
            recent_projects: Vec::new(),
            active_sessions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub name: String,
    pub path: PathBuf,
    pub valid: bool,
    pub external: bool,
    /// The project's folder is gone from disk. Distinct from `!valid`, which
    /// also covers a folder that exists but has an unreadable/unsupported
    /// manifest. Drives whether the launcher offers "Remove from List"
    /// (a missing folder can never be moved to Trash, so it would otherwise be
    /// stuck in the list forever).
    pub missing: bool,
    pub status: String,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorLaunchPlan {
    pub executable: PathBuf,
    pub project_path: PathBuf,
    pub log_path: PathBuf,
}

pub trait Trash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError>;
}

pub struct SystemTrash;

impl Trash for SystemTrash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError> {
        move_to_system_trash(path)
    }
}

fn move_to_system_trash(path: &Path) -> Result<(), LauncherError> {
    move_to_system_trash_platform(path)
}

#[cfg(target_os = "macos")]
fn move_to_system_trash_platform(path: &Path) -> Result<(), LauncherError> {
    let url = if path.is_dir() {
        NSURL::from_directory_path(path)
    } else {
        NSURL::from_file_path(path)
    }
    .ok_or_else(|| LauncherError::TrashFailed(format!("invalid path: {}", path.display())))?;
    let mut resulting_url = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut resulting_url))
        .map_err(|err| LauncherError::TrashFailed(format!("{err:?}")))
}

#[cfg(not(target_os = "macos"))]
fn move_to_system_trash_platform(path: &Path) -> Result<(), LauncherError> {
    trash::delete(path).map_err(|err| LauncherError::TrashFailed(err.to_string()))
}

#[derive(Debug, Clone)]
pub struct LauncherStore {
    paths: AcaciaPaths,
}

impl LauncherStore {
    pub fn default() -> Result<Self, LauncherError> {
        Ok(Self {
            paths: AcaciaPaths::discover()?,
        })
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            paths: AcaciaPaths::from_root(root.into()),
        }
    }

    pub fn paths(&self) -> &AcaciaPaths {
        &self.paths
    }

    pub fn settings_path(&self) -> PathBuf {
        self.paths.launcher_settings_file()
    }

    pub fn state_path(&self) -> PathBuf {
        self.paths.launcher_state_file()
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.paths.launcher_logs_dir()
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.paths.launcher_cache_dir()
    }

    pub fn ensure_dirs(&self) -> Result<(), LauncherError> {
        fs::create_dir_all(self.paths.settings_dir())?;
        fs::create_dir_all(self.paths.state_dir())?;
        fs::create_dir_all(self.logs_dir())?;
        fs::create_dir_all(self.cache_dir())?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<LauncherConfig, LauncherError> {
        self.ensure_dirs()?;
        let settings_path = self.settings_path();
        let state_path = self.state_path();
        let settings_exists = settings_path.exists();
        let state_exists = state_path.exists();
        let settings = if settings_exists {
            toml::from_str::<LauncherSettingsFile>(&fs::read_to_string(&settings_path)?)?
        } else {
            LauncherSettingsFile::default()
        };
        let state = if state_exists {
            toml::from_str::<LauncherStateFile>(&fs::read_to_string(&state_path)?)?
        } else {
            LauncherStateFile::default()
        };
        let mut config = LauncherConfig {
            project_root: settings.project_root,
            known_projects: state.known_projects,
            recent_projects: state.recent_projects,
            active_sessions: state.active_sessions,
        };
        config.project_root = expand_user_path(&config.project_root)?;
        config.known_projects = normalize_records(std::mem::take(&mut config.known_projects))?;
        config.recent_projects = normalize_records(std::mem::take(&mut config.recent_projects))?;
        if !settings_exists || !state_exists {
            self.save_config(&config)?;
        }
        Ok(config)
    }

    pub fn save_config(&self, config: &LauncherConfig) -> Result<(), LauncherError> {
        self.ensure_dirs()?;
        let settings = LauncherSettingsFile {
            project_root: config.project_root.clone(),
        };
        let state = LauncherStateFile {
            known_projects: config.known_projects.clone(),
            recent_projects: config.recent_projects.clone(),
            active_sessions: config.active_sessions.clone(),
        };
        fs::write(self.settings_path(), toml::to_string_pretty(&settings)?)?;
        fs::write(self.state_path(), toml::to_string_pretty(&state)?)?;
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LauncherSettingsFile {
    project_root: PathBuf,
}

impl Default for LauncherSettingsFile {
    fn default() -> Self {
        Self {
            project_root: default_project_root(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LauncherStateFile {
    known_projects: Vec<ProjectRecord>,
    recent_projects: Vec<ProjectRecord>,
    active_sessions: Vec<EditorSession>,
}

fn normalize_records(records: Vec<ProjectRecord>) -> Result<Vec<ProjectRecord>, LauncherError> {
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::new();
    for record in records {
        let path = expand_user_path(&record.path)?;
        if seen.insert(path.clone()) {
            normalized.push(ProjectRecord {
                path,
                last_opened_unix: record.last_opened_unix,
            });
        }
    }
    Ok(normalized)
}

pub fn default_project_root() -> PathBuf {
    dirs::home_dir()
        .map(|home| home.join("Documents").join("Acacia"))
        .unwrap_or_else(|| PathBuf::from("Documents/Acacia"))
}

pub fn expand_user_path(path: &Path) -> Result<PathBuf, LauncherError> {
    let text = path.to_string_lossy();
    if text == "~" {
        return dirs::home_dir().ok_or(LauncherError::MissingUserHome);
    }
    if let Some(rest) = text.strip_prefix("~/") {
        return dirs::home_dir()
            .map(|home| home.join(rest))
            .ok_or(LauncherError::MissingUserHome);
    }
    Ok(path.to_path_buf())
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
    let mut paths = BTreeMap::<PathBuf, Option<u64>>::new();
    if let Ok(entries) = fs::read_dir(&config.project_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("acacia.toml").exists() {
                paths.entry(path).or_insert(None);
            }
        }
    }
    for record in &config.known_projects {
        paths
            .entry(record.path.clone())
            .or_insert(record.last_opened_unix);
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
            apply_editor_manifest_compatibility(
                project_info(config, path, last_opened_unix),
                editor_manifest,
            )
        })
        .collect()
}

fn project_info(
    config: &LauncherConfig,
    path: PathBuf,
    last_opened_unix: Option<u64>,
) -> ProjectInfo {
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
                        requested_engine_packages: manifest.engine.packages.enabled.clone(),
                        engine_packages: Vec::new(),
                        platform_targets: Vec::new(),
                        last_opened_unix,
                    };
                }
            };
            let platform_targets = enabled_platform_build_targets(&resolved)
                .into_iter()
                .map(|target| target.label.to_string())
                .collect();
            ProjectInfo {
                name: manifest.project.name,
                path,
                valid: true,
                external,
                missing: false,
                status: "Ready".to_string(),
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
            requested_engine_packages: Vec::new(),
            engine_packages: Vec::new(),
            platform_targets: Vec::new(),
            last_opened_unix,
        },
    }
}

pub fn create_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    name: &str,
    engine_packages: &[String],
) -> Result<ProjectInfo, LauncherError> {
    create_project_with_git(store, config, name, engine_packages, false)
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
        return Err(LauncherError::ProjectAlreadyExists(
            project_dir.display().to_string(),
        ));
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

    add_known_project(config, project_dir.clone());
    mark_recent(config, project_dir.clone());
    store.save_config(config)?;
    Ok(project_info(config, project_dir, Some(now_unix())))
}

pub fn slug_from_project_name(name: &str) -> Result<String, LauncherError> {
    let mut slug = String::new();
    let mut previous_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            previous_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace())
            && !previous_dash
            && !slug.is_empty()
        {
            slug.push('-');
            previous_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        return Err(LauncherError::InvalidProjectName);
    }
    Ok(slug)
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
    add_known_project(config, path.clone());
    store.save_config(config)?;
    Ok(project_info(config, path, None))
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
    let selected = selected_engine_packages
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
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

/// Launcher-facing template presets, backed by the bundled editor build
/// profiles' `[template]` metadata (the same profiles the CLI's `--template`
/// flag resolves to). Returned as (id, display name) pairs in menu order.
pub fn template_presets() -> Result<Vec<(String, String)>, LauncherError> {
    Ok(bundled_template_presets()?
        .into_iter()
        .map(|preset| (preset.id, preset.label))
        .collect())
}

/// The template preset the New Project wizard selects by default, backed by
/// the bundled editor build profiles' `[template]` metadata.
pub fn default_template_id() -> Result<String, LauncherError> {
    Ok(acacia_engine_packages::default_template_id()?)
}

/// Resolve a template preset id to the package set a new project starts with
/// (the profile's packages plus the host platform target), for the wizard's
/// preset buttons to apply over the manual per-package checkboxes.
pub fn packages_for_template(id: &str) -> Result<Vec<String>, LauncherError> {
    Ok(template_project_packages(id)?)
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

fn add_known_project(config: &mut LauncherConfig, path: PathBuf) {
    if !config
        .known_projects
        .iter()
        .any(|record| record.path == path)
    {
        config.known_projects.push(ProjectRecord {
            path,
            last_opened_unix: None,
        });
    }
}

fn mark_recent(config: &mut LauncherConfig, path: PathBuf) {
    let now = now_unix();
    upsert_record(&mut config.known_projects, path.clone(), Some(now));
    config.recent_projects.retain(|record| record.path != path);
    config.recent_projects.insert(
        0,
        ProjectRecord {
            path,
            last_opened_unix: Some(now),
        },
    );
    config.recent_projects.truncate(20);
}

fn upsert_record(records: &mut Vec<ProjectRecord>, path: PathBuf, last_opened_unix: Option<u64>) {
    if let Some(record) = records.iter_mut().find(|record| record.path == path) {
        record.last_opened_unix = last_opened_unix.or(record.last_opened_unix);
    } else {
        records.push(ProjectRecord {
            path,
            last_opened_unix,
        });
    }
}

pub fn launch_plan(
    store: &LauncherStore,
    project_path: impl AsRef<Path>,
) -> Result<EditorLaunchPlan, LauncherError> {
    let project_path = expand_user_path(project_path.as_ref())?;
    if !project_path.exists() {
        return Err(LauncherError::ProjectNotFound(
            project_path.display().to_string(),
        ));
    }
    let executable = resolve_editor_executable()?;
    launch_plan_with_editor(store, project_path, executable)
}

pub fn launch_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    project_path: impl AsRef<Path>,
) -> Result<Child, LauncherError> {
    let plan = launch_plan(store, project_path)?;
    store.ensure_dirs()?;
    let stdout = open_launch_log(&plan.log_path)?;
    let stderr = stdout.try_clone()?;
    let mut command = Command::new(&plan.executable);
    command
        .env("ACACIA_EDITOR_PROJECT", &plan.project_path)
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    if std::env::var_os("ACACIA_EDITOR_DOTNET_DIR").is_none() {
        if let Some(dotnet_dir) = bundled_editor_dotnet_dir(&plan.executable) {
            command.env("ACACIA_EDITOR_DOTNET_DIR", dotnet_dir);
        }
    }
    let child = command.spawn()?;

    config.active_sessions.push(EditorSession {
        project_path: plan.project_path.clone(),
        pid: child.id(),
    });
    mark_recent(config, plan.project_path);
    store.save_config(config)?;
    Ok(child)
}

fn open_launch_log(path: &Path) -> Result<File, LauncherError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(OpenOptions::new().create(true).append(true).open(path)?)
}

fn launch_plan_with_editor(
    store: &LauncherStore,
    project_path: PathBuf,
    executable: PathBuf,
) -> Result<EditorLaunchPlan, LauncherError> {
    ensure_editor_build_supports_project(&executable, &project_path)?;
    let log_path = store
        .logs_dir()
        .join(format!("editor-{}.log", sanitize_filename(&project_path)));
    Ok(EditorLaunchPlan {
        executable,
        project_path,
        log_path,
    })
}

pub fn load_editor_package_manifest_for_executable(
    executable: &Path,
) -> Result<Option<EditorPackageBuildManifest>, LauncherError> {
    for path in editor_package_manifest_candidates_from_executable(executable) {
        if path.exists() {
            let text = fs::read_to_string(&path).map_err(|source| {
                LauncherError::EditorPackageManifestRead {
                    path: path.display().to_string(),
                    source,
                }
            })?;
            let manifest = serde_json::from_str(&text).map_err(|source| {
                LauncherError::EditorPackageManifestParse {
                    path: path.display().to_string(),
                    source,
                }
            })?;
            return Ok(Some(manifest));
        }
    }
    Ok(None)
}

pub fn current_editor_package_manifest() -> Result<Option<EditorPackageBuildManifest>, LauncherError>
{
    let executable = resolve_editor_executable()?;
    load_editor_package_manifest_for_executable(&executable)
}

fn apply_editor_manifest_compatibility(
    mut project: ProjectInfo,
    editor_manifest: Option<&EditorPackageBuildManifest>,
) -> ProjectInfo {
    let Some(manifest) = editor_manifest else {
        return project;
    };
    if !project.valid {
        return project;
    }
    let missing = missing_editor_packages_for_enabled(manifest, &project.engine_packages);
    if !missing.is_empty() {
        project.valid = false;
        project.status = format!(
            "Unsupported by editor build {}: missing {}",
            manifest.mode,
            missing.join(", ")
        );
    }
    project
}

fn ensure_editor_build_supports_project(
    executable: &Path,
    project_path: &Path,
) -> Result<(), LauncherError> {
    let Some(manifest) = load_editor_package_manifest_for_executable(executable)? else {
        return Ok(());
    };
    let project_manifest = ProjectManifest::load(project_path)?;
    let project_packages = project_manifest.resolve_engine_packages()?;
    let missing = manifest.missing_packages(&project_packages);
    if missing.is_empty() {
        Ok(())
    } else {
        Err(LauncherError::UnsupportedEditorPackages {
            mode: manifest.mode,
            missing: missing.join(", "),
        })
    }
}

fn missing_editor_packages_for_enabled(
    manifest: &EditorPackageBuildManifest,
    enabled: &[String],
) -> Vec<String> {
    enabled
        .iter()
        .filter(|package| !manifest.enabled.iter().any(|enabled| enabled == *package))
        .cloned()
        .collect()
}

pub fn resolve_editor_executable() -> Result<PathBuf, LauncherError> {
    let invoked_executable = std::env::args_os().next().and_then(|value| {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            Some(path)
        } else {
            std::env::current_dir().ok().map(|dir| dir.join(path))
        }
    });

    #[cfg(target_os = "macos")]
    let bundle_path = {
        NSRunningApplication::currentApplication()
            .bundleURL()
            .and_then(|url| url.to_file_path())
            .or_else(|| {
                Some(PathBuf::from(
                    NSBundle::mainBundle().bundlePath().to_string(),
                ))
            })
    };
    #[cfg(not(target_os = "macos"))]
    let bundle_path: Option<PathBuf> = None;

    let launcher_exe = std::env::current_exe()
        .map_err(|err| LauncherError::EditorNotFound(format!("current executable: {err}")))?;
    resolve_editor_executable_from_launch_paths(
        invoked_executable.as_deref(),
        bundle_path.as_deref(),
        &launcher_exe,
    )
}

fn resolve_editor_executable_from_launch_paths(
    invoked_executable: Option<&Path>,
    bundle_path: Option<&Path>,
    current_executable: &Path,
) -> Result<PathBuf, LauncherError> {
    if let Some(editor) = bundle_path.and_then(resolve_editor_executable_from_bundle_path) {
        return Ok(editor);
    }
    if let Some(editor) =
        invoked_executable.and_then(|path| resolve_editor_executable_from_launcher_path(path).ok())
    {
        return Ok(editor);
    }
    resolve_editor_executable_from_launcher_path(current_executable)
}

fn resolve_editor_executable_from_bundle_path(bundle_path: &Path) -> Option<PathBuf> {
    if bundle_path.extension() != Some(std::ffi::OsStr::new("app")) {
        return None;
    }
    let editor = bundle_path
        .join("Contents/MacOS")
        .join(editor_binary_name());
    editor.is_file().then_some(editor)
}

fn resolve_editor_executable_from_launcher_path(
    launcher_exe: &Path,
) -> Result<PathBuf, LauncherError> {
    // The launcher binary is the bundle entry (the `.app`'s CFBundleExecutable
    // on macOS, `bin/acacia-launcher` on Linux), so the editor shell it spawns
    // is always its immediate sibling. There is no separate `acacia-editor`
    // dispatcher to fall back to, and the old sibling-`.app` fallback resolved
    // to the launcher itself -- spawning it would open a second launcher.
    let mut checked = Vec::new();

    if let Some(parent) = launcher_exe.parent() {
        let editor = parent.join(editor_binary_name());
        checked.push(editor.clone());
        if editor.exists() {
            return Ok(editor);
        }
    }

    let searched = checked
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(LauncherError::EditorNotFound(searched))
}

fn editor_binary_name() -> &'static str {
    "acacia-editor-shell"
}

fn bundled_editor_dotnet_dir(editor_executable: &Path) -> Option<PathBuf> {
    let executable_dir = editor_executable.parent()?;
    let candidate = if executable_dir.file_name() == Some(std::ffi::OsStr::new("MacOS")) {
        let contents_dir = executable_dir.parent()?;
        if contents_dir.file_name() != Some(std::ffi::OsStr::new("Contents"))
            || contents_dir.parent()?.extension() != Some(std::ffi::OsStr::new("app"))
        {
            return None;
        }
        contents_dir.join("lib/dotnet")
    } else if executable_dir.file_name() == Some(std::ffi::OsStr::new("bin")) {
        executable_dir.parent()?.join("lib/dotnet")
    } else {
        return None;
    };

    (candidate.join("Acacia.Editor.dll").is_file()
        && candidate.join("Acacia.Editor.runtimeconfig.json").is_file())
    .then_some(candidate)
}

pub fn delete_project<T: Trash>(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
    trash: &T,
) -> Result<(), LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    clean_inactive_sessions(config);
    if let Some(session) = config
        .active_sessions
        .iter()
        .find(|session| session.project_path == path && process_is_running(session.pid))
    {
        return Err(LauncherError::ProjectInUse {
            path: path.display().to_string(),
            pid: session.pid,
        });
    }
    if !path.exists() {
        return Err(LauncherError::ProjectNotFound(path.display().to_string()));
    }
    trash.move_to_trash(&path)?;
    remove_project_records(config, &path);
    store.save_config(config)
}

/// Drop a project from the launcher's known/recent lists without touching its
/// filesystem folder. Unlike `delete_project`, this never moves anything to
/// Trash: it exists for externally-registered projects, where "remove from
/// the launcher" and "delete the folder" are two different user intents that
/// the launcher previously conflated into a single always-Trash action.
pub fn unregister_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<(), LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    clean_inactive_sessions(config);
    if let Some(session) = config
        .active_sessions
        .iter()
        .find(|session| session.project_path == path && process_is_running(session.pid))
    {
        return Err(LauncherError::ProjectInUse {
            path: path.display().to_string(),
            pid: session.pid,
        });
    }
    remove_project_records(config, &path);
    store.save_config(config)
}

/// The pid of a still-running editor session for `path`, if the launcher has
/// one on record; prunes any session whose process has already exited first.
/// Used by the resident launcher (L9) to avoid spawning a second editor
/// process against a project that is already open, instead of the previous
/// one-shot "quit after first Open Editor" behavior.
pub fn active_session_pid(config: &mut LauncherConfig, path: &Path) -> Option<u32> {
    clean_inactive_sessions(config);
    config
        .active_sessions
        .iter()
        .find(|session| session.project_path == path)
        .map(|session| session.pid)
}

pub fn reveal_project(path: impl AsRef<Path>) -> Result<(), LauncherError> {
    opener::reveal(path.as_ref()).map_err(|err| LauncherError::RevealFailed(err.to_string()))
}

fn remove_project_records(config: &mut LauncherConfig, path: &Path) {
    config.known_projects.retain(|record| record.path != path);
    config.recent_projects.retain(|record| record.path != path);
    config
        .active_sessions
        .retain(|session| session.project_path != path);
}

fn clean_inactive_sessions(config: &mut LauncherConfig) {
    config
        .active_sessions
        .retain(|session| process_is_running(session.pid));
}

#[cfg(unix)]
fn process_is_running(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn process_is_running(_pid: u32) -> bool {
    false
}

fn sanitize_filename(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockTrash {
        paths: RefCell<Vec<PathBuf>>,
    }

    impl MockTrash {
        fn new() -> Self {
            Self {
                paths: RefCell::new(Vec::new()),
            }
        }
    }

    impl Trash for MockTrash {
        fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError> {
            self.paths.borrow_mut().push(path.to_path_buf());
            Ok(())
        }
    }

    fn packages(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    fn profile_packages(id: &str) -> Vec<String> {
        let mut packages = acacia_engine_packages::resolve_bundled_editor_build_profile(id)
            .unwrap()
            .profile
            .packages;
        packages.retain(|package| {
            package != "*"
                && acacia_engine_packages::package_spec(package)
                    .map_or(true, |spec| spec.domain != EnginePackageDomain::Editor)
        });
        if !packages.is_empty() {
            packages.push(acacia_engine_packages::host_platform_package_id().to_string());
        }
        packages
    }

    fn write_editor_manifest(
        dir: &Path,
        mode: &str,
        requested: &[&str],
    ) -> EditorPackageBuildManifest {
        fs::create_dir_all(dir).unwrap();
        let packages = resolve_engine_packages(requested.iter().copied()).unwrap();
        let manifest = EditorPackageBuildManifest::new(mode, &packages);
        fs::write(
            dir.join(acacia_engine_packages::EDITOR_BUILD_MANIFEST_FILE),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();
        manifest
    }

    #[test]
    fn store_creates_split_settings_and_state_with_default_project_root() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("user"));
        let config = store.load_config().unwrap();

        assert_eq!(config.project_root, default_project_root());
        assert!(store.settings_path().exists());
        assert!(store.state_path().exists());
        assert!(store.logs_dir().is_dir());
        assert!(store.cache_dir().is_dir());
    }

    #[test]
    fn set_project_root_expands_and_persists() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        let root = temp.path().join("Projects");

        set_project_root(&store, &mut config, &root).unwrap();
        let reloaded = store.load_config().unwrap();

        assert_eq!(reloaded.project_root, root);
        assert!(reloaded.project_root.is_dir());
    }

    #[test]
    fn launcher_settings_and_state_use_explicit_snake_case_schema_names() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        config.project_root = temp.path().join("projects");
        config.known_projects.push(ProjectRecord {
            path: temp.path().join("known"),
            last_opened_unix: Some(7),
        });
        config.active_sessions.push(EditorSession {
            project_path: temp.path().join("running"),
            pid: 42,
        });

        store.save_config(&config).unwrap();
        let settings = fs::read_to_string(store.settings_path()).unwrap();
        let state = fs::read_to_string(store.state_path()).unwrap();

        assert!(settings.contains("project_root"));
        assert!(!settings.contains("known_projects"));
        assert!(state.contains("known_projects"));
        assert!(state.contains("last_opened_unix"));
        assert!(state.contains("active_sessions"));
        assert!(state.contains("project_path"));
        assert!(!state.contains("project_root"));
    }

    #[test]
    fn create_project_scaffolds_real_manifest_and_tracks_recent() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

        let info = create_project_with_git(
            &store,
            &mut config,
            "Card Grid",
            &profile_packages("2d"),
            true,
        )
        .unwrap();

        assert_eq!(info.name, "card-grid");
        assert!(info.path.join("acacia.toml").exists());
        assert!(info.valid);
        assert!(info
            .engine_packages
            .iter()
            .any(|package| package == "acacia-render2d"));
        assert_eq!(config.recent_projects[0].path, info.path);
    }

    #[test]
    fn create_project_rejects_duplicate_slug() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

        create_project_with_git(&store, &mut config, "Sample", &profile_packages("3d"), true)
            .unwrap();
        let err =
            create_project_with_git(&store, &mut config, "Sample", &profile_packages("3d"), true)
                .unwrap_err();

        assert!(matches!(err, LauncherError::ProjectAlreadyExists(_)));
    }

    #[test]
    fn template_presets_resolve_to_project_package_sets() {
        for (id, _name) in template_presets().unwrap() {
            let packages = packages_for_template(&id).unwrap();
            assert_eq!(&packages, &profile_packages(&id));
        }
    }

    #[test]
    fn default_template_id_is_one_of_the_template_presets() {
        let default_id = default_template_id().unwrap();
        assert!(template_presets()
            .unwrap()
            .iter()
            .any(|(id, _name)| *id == default_id));
    }

    #[test]
    fn packages_for_template_rejects_an_unknown_id() {
        let err = packages_for_template("does-not-exist").unwrap_err();
        assert!(matches!(err, LauncherError::EditorBuildProfile(_)));
    }

    #[test]
    fn create_project_with_a_template_preset_scaffolds_the_same_packages_as_the_cli() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

        let packages = packages_for_template("2d").unwrap();
        let info =
            create_project_with_git(&store, &mut config, "Preset 2D", &packages, true).unwrap();

        assert!(info
            .engine_packages
            .iter()
            .any(|package| package == "acacia-render2d"));
    }

    #[test]
    fn package_options_for_selection_show_selected_dependencies_and_required_packages() {
        let selected = packages(&["acacia-render2d", "acacia-ui"]);
        let packages = package_options_for_selection(&selected).unwrap();
        let core = packages
            .iter()
            .find(|package| package.id == "acacia-core")
            .unwrap();
        let render = packages
            .iter()
            .find(|package| package.id == "acacia-render")
            .unwrap();
        let render2d = packages
            .iter()
            .find(|package| package.id == "acacia-render2d")
            .unwrap();

        assert!(core.enabled);
        assert!(!core.requested);
        assert!(!core.editable);
        assert!(render.enabled);
        assert!(render.supported);
        assert!(!render.requested);
        assert!(render.editable);
        assert!(render2d.enabled);
        assert!(render2d.supported);
        assert!(render2d.requested);
        assert!(render2d.editable);
    }

    #[test]
    fn package_options_disable_packages_unsupported_by_editor_manifest() {
        let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
        let manifest = EditorPackageBuildManifest::new("core", &core);
        let packages =
            package_options_for_selection_with_editor_manifest(&Vec::new(), Some(&manifest))
                .unwrap();
        let render2d = packages
            .iter()
            .find(|package| package.id == "acacia-render2d")
            .unwrap();
        let core = packages
            .iter()
            .find(|package| package.id == "acacia-core")
            .unwrap();

        assert!(core.supported);
        assert!(!core.editable);
        assert!(!render2d.supported);
        assert!(!render2d.editable);
    }

    #[test]
    fn create_project_with_selected_packages_writes_requested_manifest_packages() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
        let selected = packages(&["acacia-render2d", "acacia-ui", "acacia-platform-macos"]);
        let info = create_project_with_git(&store, &mut config, "Package Choice", &selected, true)
            .unwrap();

        let manifest = ProjectManifest::load(&info.path).unwrap();
        assert_eq!(manifest.engine.packages.enabled, selected);
        assert!(info
            .engine_packages
            .iter()
            .any(|package| package == "acacia-render"));
        assert!(info
            .engine_packages
            .iter()
            .any(|package| package == "acacia-input"));
    }

    #[test]
    fn create_project_rejects_required_package_selection() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
        let selected = packages(&["acacia-core"]);

        let err = create_project_with_git(&store, &mut config, "Package Reject", &selected, true)
            .unwrap_err();

        assert!(matches!(err, LauncherError::ProjectCreate(_)));
    }

    #[test]
    fn scan_merges_project_root_and_external_known_projects() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        let root = temp.path().join("projects");
        set_project_root(&store, &mut config, &root).unwrap();

        create_project_with_git(
            &store,
            &mut config,
            "Root Project",
            &profile_packages("3d"),
            true,
        )
        .unwrap();
        let external = temp.path().join("external");
        acacia_project::scaffold::create_project(
            &external,
            "external",
            acacia_project::scaffold::ScaffoldOptions {
                skip_git_init: true,
                ..acacia_project::scaffold::ScaffoldOptions::default()
            },
        )
        .unwrap();
        register_project(&store, &mut config, &external).unwrap();

        let projects = scan_projects(&config);

        assert_eq!(projects.len(), 2);
        assert!(projects.iter().any(|project| !project.external));
        assert!(projects.iter().any(|project| project.external));
    }

    #[test]
    fn scan_reports_invalid_manifest_without_dropping_project() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        let root = temp.path().join("projects");
        set_project_root(&store, &mut config, &root).unwrap();
        let invalid = root.join("bad");
        fs::create_dir_all(&invalid).unwrap();
        fs::write(invalid.join("acacia.toml"), "[invalid").unwrap();

        let projects = scan_projects(&config);

        assert_eq!(projects.len(), 1);
        assert!(!projects[0].valid);
        assert!(projects[0].status.contains("failed to parse"));
    }

    #[test]
    fn project_info_flags_a_missing_folder_regardless_of_location() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("projects");
        let config = LauncherConfig {
            project_root: root.clone(),
            ..LauncherConfig::default()
        };

        // Inside the project root but deleted from disk: the row must report
        // `missing` so the launcher can still offer "Remove from List" (there
        // is nothing to Trash), otherwise it is stuck in the list forever.
        let internal_missing = project_info(&config, root.join("gone"), None);
        assert!(internal_missing.missing);
        assert!(!internal_missing.external);
        assert!(!internal_missing.valid);

        // Outside the project root and deleted from disk: also removable.
        let external_missing = project_info(&config, temp.path().join("outside-gone"), None);
        assert!(external_missing.missing);
        assert!(external_missing.external);
        assert!(!external_missing.valid);

        // Inside the project root with a real folder: present, not missing.
        let internal_path = root.join("present");
        acacia_project::scaffold::create_project_with_packages(
            &internal_path,
            "present",
            PackageScaffoldOptions {
                force: false,
                engine_packages: packages(&["acacia-render2d"]),
                skip_git_init: true,
                engine_paths: None,
            },
        )
        .unwrap();
        let internal_present = project_info(&config, internal_path, None);
        assert!(!internal_present.missing);
        assert!(!internal_present.external);
        assert!(internal_present.valid);

        // Outside the project root with a real folder: present and external.
        let external_path = temp.path().join("outside-present");
        acacia_project::scaffold::create_project_with_packages(
            &external_path,
            "outside-present",
            PackageScaffoldOptions {
                force: false,
                engine_packages: packages(&["acacia-render2d"]),
                skip_git_init: true,
                engine_paths: None,
            },
        )
        .unwrap();
        let external_present = project_info(&config, external_path, None);
        assert!(!external_present.missing);
        assert!(external_present.external);
        assert!(external_present.valid);
    }

    #[test]
    fn scan_marks_project_invalid_when_editor_manifest_lacks_packages() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        let root = temp.path().join("projects");
        set_project_root(&store, &mut config, &root).unwrap();
        acacia_project::scaffold::create_project_with_packages(
            &root.join("render-project"),
            "render-project",
            PackageScaffoldOptions {
                force: false,
                engine_packages: packages(&["acacia-render3d"]),
                skip_git_init: true,
                engine_paths: None,
            },
        )
        .unwrap();
        let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
        let manifest = EditorPackageBuildManifest::new("core", &core);

        let projects = scan_projects_with_editor_manifest(&config, Some(&manifest));

        assert_eq!(projects.len(), 1);
        assert!(!projects[0].valid);
        assert!(projects[0].status.contains("missing acacia-render"));
        assert!(projects[0].status.contains("acacia-render3d"));
    }

    #[test]
    fn resolve_editor_executable_prefers_same_bundle_editor_binary() {
        // In the unified `.app` the launcher binary itself is the bundle entry
        // (`Contents/MacOS/acacia`, the CFBundleExecutable), so the editor shell
        // resolves as its immediate sibling.
        let temp = tempfile::tempdir().unwrap();
        let macos_dir = temp.path().join("target/dev-app/acacia.app/Contents/MacOS");
        let launcher = macos_dir.join("acacia");
        let editor = macos_dir.join("acacia-editor-shell");
        fs::create_dir_all(&macos_dir).unwrap();
        fs::write(&launcher, b"").unwrap();
        fs::write(&editor, b"").unwrap();

        let resolved = resolve_editor_executable_from_launcher_path(&launcher).unwrap();

        assert_eq!(resolved, editor);
    }

    #[test]
    fn resolve_editor_executable_uses_app_bundle_when_current_exe_follows_symlink() {
        let temp = tempfile::tempdir().unwrap();
        let app_dir = temp.path().join("acacia.app");
        let editor = app_dir.join("Contents/MacOS/acacia-editor-shell");
        fs::create_dir_all(editor.parent().unwrap()).unwrap();
        fs::write(&editor, b"").unwrap();

        let canonical_dir = temp.path().join("target/debug");
        let canonical_launcher = canonical_dir.join("acacia-launcher");
        let canonical_editor = canonical_dir.join("acacia-editor-shell");
        fs::create_dir_all(&canonical_dir).unwrap();
        fs::write(&canonical_launcher, b"").unwrap();
        fs::write(&canonical_editor, b"").unwrap();

        assert_eq!(
            resolve_editor_executable_from_launch_paths(
                Some(&canonical_launcher),
                Some(&app_dir),
                &canonical_launcher,
            )
            .unwrap(),
            editor
        );
    }

    #[test]
    fn resolve_editor_executable_falls_back_to_sibling_binary() {
        let temp = tempfile::tempdir().unwrap();
        let bin_dir = temp.path().join("target/release");
        let launcher = bin_dir.join("acacia-launcher");
        let editor = bin_dir.join("acacia-editor-shell");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::write(&launcher, b"").unwrap();
        fs::write(&editor, b"").unwrap();

        let resolved = resolve_editor_executable_from_launcher_path(&launcher).unwrap();

        assert_eq!(resolved, editor);
    }

    #[test]
    fn bundled_editor_dotnet_dir_tracks_macos_and_linux_layouts() {
        let temp = tempfile::tempdir().unwrap();
        let macos_editor = temp
            .path()
            .join("Acacia.app/Contents/MacOS/acacia-editor-shell");
        let macos_dotnet = temp.path().join("Acacia.app/Contents/lib/dotnet");
        fs::create_dir_all(macos_editor.parent().unwrap()).unwrap();
        fs::create_dir_all(&macos_dotnet).unwrap();
        fs::write(macos_dotnet.join("Acacia.Editor.dll"), b"").unwrap();
        fs::write(macos_dotnet.join("Acacia.Editor.runtimeconfig.json"), b"{}").unwrap();

        assert_eq!(bundled_editor_dotnet_dir(&macos_editor), Some(macos_dotnet));

        let linux_editor = temp.path().join("acacia-ubuntu/bin/acacia-editor-shell");
        let linux_dotnet = temp.path().join("acacia-ubuntu/lib/dotnet");
        fs::create_dir_all(linux_editor.parent().unwrap()).unwrap();
        fs::create_dir_all(&linux_dotnet).unwrap();
        fs::write(linux_dotnet.join("Acacia.Editor.dll"), b"").unwrap();
        fs::write(linux_dotnet.join("Acacia.Editor.runtimeconfig.json"), b"{}").unwrap();

        assert_eq!(bundled_editor_dotnet_dir(&linux_editor), Some(linux_dotnet));
        assert_eq!(
            bundled_editor_dotnet_dir(&temp.path().join("target/debug/acacia-editor-shell")),
            None
        );
    }

    #[test]
    fn launch_plan_uses_resolved_editor_and_log_dir() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let editor = temp.path().join("target/release/acacia-editor-shell");
        let project = temp.path().join("project");
        fs::create_dir_all(&project).unwrap();

        let plan = launch_plan_with_editor(&store, project.clone(), editor.clone()).unwrap();

        assert_eq!(plan.executable, editor);
        assert_eq!(plan.project_path, project);
        assert!(plan.log_path.starts_with(store.logs_dir()));
    }

    #[test]
    fn launch_plan_rejects_project_unsupported_by_editor_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let bin_dir = temp.path().join("target/release");
        let editor = bin_dir.join("acacia-editor-shell");
        let project = temp.path().join("project");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::write(&editor, b"").unwrap();
        write_editor_manifest(&bin_dir, "core", &[]);
        acacia_project::scaffold::create_project_with_packages(
            &project,
            "project",
            PackageScaffoldOptions {
                force: false,
                engine_packages: packages(&["acacia-render3d"]),
                skip_git_init: true,
                engine_paths: None,
            },
        )
        .unwrap();

        let err = launch_plan_with_editor(&store, project, editor).unwrap_err();

        assert!(matches!(
            err,
            LauncherError::UnsupportedEditorPackages { .. }
        ));
        assert!(err.to_string().contains("acacia-render3d"));
    }

    #[test]
    fn delete_project_uses_trash_and_removes_records() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
        let info = create_project_with_git(
            &store,
            &mut config,
            "Delete Me",
            &profile_packages("3d"),
            true,
        )
        .unwrap();
        let trash = MockTrash::new();

        delete_project(&store, &mut config, &info.path, &trash).unwrap();

        assert_eq!(trash.paths.borrow().as_slice(), &[info.path]);
        assert!(config.known_projects.is_empty());
        assert!(config.recent_projects.is_empty());
    }

    #[test]
    fn unregister_project_removes_records_without_trashing() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
        let info = create_project_with_git(
            &store,
            &mut config,
            "Unregister Me",
            &profile_packages("3d"),
            true,
        )
        .unwrap();

        unregister_project(&store, &mut config, &info.path).unwrap();

        assert!(info.path.exists(), "unregister must not touch the folder");
        assert!(config.known_projects.is_empty());
        assert!(config.recent_projects.is_empty());
    }

    #[test]
    fn unregister_project_rejects_a_project_with_a_running_session() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
        let info =
            create_project_with_git(&store, &mut config, "In Use", &profile_packages("3d"), true)
                .unwrap();
        config.active_sessions.push(EditorSession {
            project_path: info.path.clone(),
            pid: std::process::id(),
        });

        let err = unregister_project(&store, &mut config, &info.path).unwrap_err();

        assert!(matches!(err, LauncherError::ProjectInUse { .. }));
    }

    #[test]
    fn active_session_pid_reports_a_running_session_and_prunes_stale_ones() {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let mut config = store.load_config().unwrap();
        let running = temp.path().join("running-project");
        let stale = temp.path().join("stale-project");
        // A pid that used to be real but has already exited, so
        // `process_is_running` reports it as gone without relying on any
        // particular pid_max/reuse assumption of the test host.
        let mut dead = Command::new("true").spawn().unwrap();
        let dead_pid = dead.id();
        dead.wait().unwrap();
        config.active_sessions.push(EditorSession {
            project_path: running.clone(),
            pid: std::process::id(),
        });
        config.active_sessions.push(EditorSession {
            project_path: stale.clone(),
            pid: dead_pid,
        });

        assert_eq!(
            active_session_pid(&mut config, &running),
            Some(std::process::id())
        );
        assert_eq!(active_session_pid(&mut config, &stale), None);
        assert_eq!(config.active_sessions.len(), 1);
    }

    #[test]
    #[ignore = "moves a temporary directory to the operating system Trash"]
    fn system_trash_moves_directory_to_os_trash() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("trash-check");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("marker.txt"), "trash").unwrap();

        SystemTrash.move_to_trash(&project).unwrap();

        assert!(!project.exists());
    }

    /// INVARIANT (finding N13): `AppWindow` must be resizable, mirroring the
    /// editor's `MainWindow`. Fixed `width:`/`height:` bindings pin min == max,
    /// which makes the winit backend report the window as non-resizable and
    /// drops the native maximize control -- `preferred-width`/`preferred-height`
    /// (leaving min != max) plus a `min-width`/`min-height` floor keeps the
    /// window able to grow.
    #[test]
    fn app_window_is_resizable() {
        let main_src = include_str!("../ui/main.slint");
        let start = main_src
            .find("export component AppWindow")
            .expect("AppWindow must exist");
        let end = main_src[start..]
            .find("\n\n")
            .map(|n| start + n)
            .unwrap_or(main_src.len());
        let header = &main_src[start..end];

        assert!(
            header.contains("preferred-width:") && header.contains("preferred-height:"),
            "the window root must set preferred-width/preferred-height, not a fixed size"
        );
        assert!(
            header.contains("min-width:") && header.contains("min-height:"),
            "the window root must set a min-width/min-height floor"
        );
        assert!(
            !header.contains("\n    width:") && !header.contains("\n    height:"),
            "the window root must not ALSO bind a fixed width:/height: (that would re-pin \
             min == max)"
        );
        assert!(
            !header.contains("max-width:") && !header.contains("max-height:"),
            "the window root must not cap max-width/max-height (that re-pins min == max and \
             makes it non-resizable again)"
        );
    }
}
