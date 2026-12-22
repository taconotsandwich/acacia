use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use acacia_editor_protocol::editor_lock::OpenEditor;
use acacia_editor_protocol::startup::{STARTUP_DIR_ENV, StartupFiles};
use acacia_engine_packages::{
    EDITOR_BUILD_MANIFEST_FILE, EditorPackageBuildManifest, parse_editor_package_build_manifest,
};
use acacia_paths::install::{InstallLayout, Tool};
use acacia_project::manifest::ProjectManifest;

use acacia_core::GraphicsBackendPreference;

use crate::LauncherError;
use crate::config::{EditorSession, LauncherConfig};
use crate::project::{ProjectInfo, expand_user_path, mark_recent};
use crate::sessions::open_editor;
use crate::store::LauncherStore;

pub mod headless;
pub mod progress;
pub mod start;
pub mod watch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorLaunchPlan {
    pub executable: PathBuf,
    pub project_path: PathBuf,
    pub log_path: PathBuf,
}

/// A spawned editor, where it reports its start, and the log it writes to.
pub struct EditorLaunch {
    pub child: Child,
    pub files: StartupFiles,
    pub log_path: PathBuf,
    /// Where this launch begins in the log, which earlier launches wrote too.
    pub log_start: u64,
}

pub enum Launch {
    Started(EditorLaunch),
    /// This editor has the project open already.
    AlreadyOpen(OpenEditor),
}

pub fn launch_plan(store: &LauncherStore, project_path: impl AsRef<Path>) -> Result<EditorLaunchPlan, LauncherError> {
    let project_path = expand_user_path(project_path.as_ref())?;
    if !project_path.exists() {
        return Err(LauncherError::ProjectNotFound(project_path.display().to_string()));
    }
    let executable = resolve_editor_executable()?;
    launch_plan_with_editor(store, project_path, executable)
}

/// Start the editor on the project at `project_path`. The project is read
/// again first, so a change since the last scan stops the launch; an editor
/// that has the project open already is left alone.
pub fn launch_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    project_path: impl AsRef<Path>,
) -> Result<Launch, LauncherError> {
    let plan = launch_plan(store, project_path)?;
    start_editor(store, config, plan)
}

/// Start the editor `plan` names, unless one has its project open already.
pub(crate) fn start_editor(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    plan: EditorLaunchPlan,
) -> Result<Launch, LauncherError> {
    store.reload(config)?;
    if let Some(editor) = open_editor(config, &plan.project_path)? {
        return Ok(Launch::AlreadyOpen(editor));
    }
    let files = store.startup_files(&plan.project_path);
    // A snapshot an earlier start left behind is never read as this one's.
    match fs::remove_file(files.current()) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(LauncherError::StartupDir {
                path: files.dir().display().to_string(),
                source,
            });
        }
    }
    let log_error = |source| LauncherError::LaunchLog {
        path: plan.log_path.display().to_string(),
        source,
    };
    let (stdout, log_start) = open_launch_log(&plan.log_path).map_err(log_error)?;
    let stderr = stdout.try_clone().map_err(log_error)?;
    let mut command = editor_command(&plan, config.graphics_backend, &files);
    command.stdout(Stdio::from(stdout)).stderr(Stdio::from(stderr));
    let child = command.spawn().map_err(|source| LauncherError::EditorSpawn {
        path: plan.executable.display().to_string(),
        source,
    })?;

    config.active_sessions.push(EditorSession {
        project_path: plan.project_path.clone(),
        pid: child.id(),
    });
    mark_recent(config, plan.project_path);
    // The editor runs whether or not this is saved, and holds its project's
    // lock once it is up.
    let _ = store.save_config(config);
    Ok(Launch::Started(EditorLaunch {
        child,
        files,
        log_path: plan.log_path,
        log_start,
    }))
}

/// The editor is always told which backend to start on, so a value the
/// launcher itself inherited never decides it. It also finds Rustup's `cargo`
/// when the launcher was opened from the desktop, whose `PATH` leaves it out,
/// since plugin and script builds run `cargo` and `rustc` from `PATH`.
pub(crate) fn editor_command(
    plan: &EditorLaunchPlan,
    graphics: GraphicsBackendPreference,
    files: &StartupFiles,
) -> Command {
    let mut command = acacia_project::toolchain::editor_process_command(&plan.executable, &plan.project_path);
    command
        .env("ACACIA_GRAPHICS_BACKEND", graphics.name())
        .env(STARTUP_DIR_ENV, files.dir());
    command
}

/// The log at `path`, opened to append, and its length before this launch.
fn open_launch_log(path: &Path) -> io::Result<(File, u64)> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let start = file.metadata()?.len();
    Ok((file, start))
}

/// The log an editor opening `project_path` writes to.
pub(crate) fn log_path(store: &LauncherStore, project_path: &Path) -> PathBuf {
    let name = sanitize_filename(project_path);
    store.logs_dir().join(format!("editor-{name}.log"))
}

pub(crate) fn launch_plan_with_editor(
    store: &LauncherStore,
    project_path: PathBuf,
    executable: PathBuf,
) -> Result<EditorLaunchPlan, LauncherError> {
    ensure_editor_build_supports_project(&executable, &project_path)?;
    Ok(EditorLaunchPlan {
        executable,
        log_path: log_path(store, &project_path),
        project_path,
    })
}

pub fn load_editor_package_manifest_for_executable(
    executable: &Path,
) -> Result<Option<EditorPackageBuildManifest>, LauncherError> {
    // Only an install ships a package manifest; cargo output has none.
    let Some(path) = InstallLayout::of_executable(executable)
        .as_ref()
        .and_then(InstallLayout::bundle)
        .map(|bundle| bundle.resources_dir().join(EDITOR_BUILD_MANIFEST_FILE))
        .filter(|path| path.exists())
    else {
        return Ok(None);
    };
    let text = fs::read_to_string(&path).map_err(|source| LauncherError::EditorPackageManifestRead {
        path: path.display().to_string(),
        source,
    })?;
    let manifest =
        parse_editor_package_build_manifest(&text).map_err(|source| LauncherError::EditorPackageManifestParse {
            path: path.display().to_string(),
            source,
        })?;
    Ok(Some(manifest))
}

pub fn current_editor_package_manifest() -> Result<Option<EditorPackageBuildManifest>, LauncherError> {
    let executable = resolve_editor_executable()?;
    load_editor_package_manifest_for_executable(&executable)
}

pub(crate) fn apply_editor_manifest_support(
    mut project: ProjectInfo,
    editor_manifest: Option<&EditorPackageBuildManifest>,
) -> ProjectInfo {
    let Some(manifest) = editor_manifest else {
        return project;
    };
    if !project.valid {
        return project;
    }
    let missing = manifest.missing_packages_for_ids(&project.engine_packages);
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

fn ensure_editor_build_supports_project(executable: &Path, project_path: &Path) -> Result<(), LauncherError> {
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

pub fn resolve_editor_executable() -> Result<PathBuf, LauncherError> {
    resolve_tool(&current_program()?, Tool::Editor)
}

/// The running program, which ships with the tools that host editors.
pub fn current_program() -> Result<PathBuf, LauncherError> {
    std::env::current_exe().map_err(|err| LauncherError::EditorNotFound(format!("current executable: {err}")))
}

/// The executable of `tool` that ships with `program`.
pub(crate) fn resolve_tool(program: &Path, tool: Tool) -> Result<PathBuf, LauncherError> {
    let executable = InstallLayout::of_executable(program)
        .map(|layout| layout.tool(tool))
        .ok_or_else(|| LauncherError::EditorNotFound(program.display().to_string()))?;
    if executable.is_file() {
        Ok(executable)
    } else {
        Err(LauncherError::EditorNotFound(executable.display().to_string()))
    }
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

#[cfg(test)]
#[path = "tests/launch/mod.rs"]
mod tests;
