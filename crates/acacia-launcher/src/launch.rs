use std::io::{Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

use acacia_paths::bundle::{
    bundled_macos_contents_dir_from_executable, outer_macos_contents_dir_from_helper_executable,
};
use acacia_paths::install::{InstallLayout, Tool};

use super::lifecycle::sanitize_filename;
use super::project::mark_recent;
use super::*;

use acacia_editor_protocol::startup::StartupStatus;

/// How long a launch waits for the editor's verdict. A cold start on a large
/// project pays for GPU initialization, the managed editor assembly and a full
/// project open before the shell can answer, so this has to outlast the slowest
/// honest start rather than the common one.
pub const EDITOR_STARTUP_TIMEOUT: Duration = Duration::from_secs(120);

const EDITOR_STARTUP_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What the editor reported about opening the project it was launched with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorStartup {
    Ready,
    /// The editor named a reason the project did not open. It may still be on
    /// screen showing that reason, so the process is not assumed to be gone.
    Failed(String),
    /// The editor never answered. Distinct from `Failed`: nothing is known
    /// about the project, only that the editor stopped being worth watching.
    TimedOut,
}

/// A spawned editor process together with the log window its startup verdict
/// will appear in. The caller owns `child` exactly as it did before the verdict
/// existed, including on a failed or silent start.
pub struct EditorLaunch {
    pub child: Child,
    log_path: PathBuf,
    log_offset: u64,
}

impl EditorLaunch {
    /// Block until the editor reports the project opened, reports why it could
    /// not, or stops answering. This waits out a whole cold start, so a caller
    /// on a UI thread has to run it off that thread.
    pub fn wait_for_startup(&mut self) -> EditorStartup {
        wait_for_editor_startup(
            &self.log_path,
            self.log_offset,
            &mut self.child,
            EDITOR_STARTUP_TIMEOUT,
        )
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
) -> Result<EditorLaunch, LauncherError> {
    let plan = launch_plan(store, project_path)?;
    store.ensure_dirs()?;
    let stdout = open_launch_log(&plan.log_path)?;
    // The log is appended to across launches of the same project, so pin where
    // this session's output starts before the editor writes a byte of it.
    let log_offset = stdout.metadata()?.len();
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
    Ok(EditorLaunch {
        child,
        log_path: plan.log_path,
        log_offset,
    })
}

fn open_launch_log(path: &Path) -> Result<File, LauncherError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(OpenOptions::new().create(true).append(true).open(path)?)
}

pub(crate) fn wait_for_editor_startup(
    log_path: &Path,
    log_offset: u64,
    child: &mut Child,
    timeout: Duration,
) -> EditorStartup {
    let mut tail = match EditorLogTail::open(log_path, log_offset) {
        Ok(tail) => tail,
        Err(err) => return EditorStartup::Failed(format!("could not read the editor log: {err}")),
    };
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(startup) = tail.next_verdict() {
            return startup;
        }
        match child.try_wait() {
            Ok(None) => {}
            // The verdict is written before the shell exits, so one last read
            // settles the race between that write and the exit itself.
            Ok(Some(status)) => {
                return tail.next_verdict().unwrap_or_else(|| {
                    EditorStartup::Failed(format!(
                        "editor exited ({status}) without opening the project"
                    ))
                })
            }
            Err(err) => {
                return EditorStartup::Failed(format!("could not watch the editor process: {err}"))
            }
        }
        if Instant::now() >= deadline {
            return EditorStartup::TimedOut;
        }
        std::thread::sleep(EDITOR_STARTUP_POLL_INTERVAL);
    }
}

/// Incremental reader over an editor launch log. A poll can land in the middle
/// of a line, so the tail keeps its own read position and holds an unterminated
/// remainder back until the rest of it arrives.
struct EditorLogTail {
    file: File,
    pending: String,
}

impl EditorLogTail {
    fn open(path: &Path, offset: u64) -> Result<Self, std::io::Error> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(offset))?;
        Ok(Self {
            file,
            pending: String::new(),
        })
    }

    fn next_verdict(&mut self) -> Option<EditorStartup> {
        let mut appended = Vec::new();
        if self.file.read_to_end(&mut appended).is_err() {
            return None;
        }
        self.pending.push_str(&String::from_utf8_lossy(&appended));
        while let Some(line_end) = self.pending.find('\n') {
            let line = self.pending.drain(..=line_end).collect::<String>();
            if let Some(startup) = parse_readiness_line(&line) {
                return Some(startup);
            }
        }
        None
    }
}

fn parse_readiness_line(line: &str) -> Option<EditorStartup> {
    StartupStatus::from_line(line).map(|status| match status {
        StartupStatus::Ready => EditorStartup::Ready,
        StartupStatus::Failed(reason) => EditorStartup::Failed(reason),
    })
}

pub(crate) fn launch_plan_with_editor(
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
    let mut candidates = Vec::new();
    if let Some(contents_dir) = outer_macos_contents_dir_from_helper_executable(executable) {
        candidates.push(
            contents_dir
                .join("Resources")
                .join(EDITOR_BUILD_MANIFEST_FILE),
        );
    }
    candidates.extend(editor_package_manifest_candidates_from_executable(
        executable,
    ));

    for path in candidates {
        if path.exists() {
            let text = fs::read_to_string(&path).map_err(|source| {
                LauncherError::EditorPackageManifestRead {
                    path: path.display().to_string(),
                    source,
                }
            })?;
            let manifest = parse_editor_package_build_manifest_v1(&text).map_err(|source| {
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

pub(super) fn apply_editor_manifest_support(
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
    let launcher = std::env::current_exe()
        .map_err(|err| LauncherError::EditorNotFound(format!("current executable: {err}")))?;
    resolve_editor_executable_for(&launcher)
}

/// The editor that ships with the launcher at `launcher`.
pub(crate) fn resolve_editor_executable_for(launcher: &Path) -> Result<PathBuf, LauncherError> {
    let editor = InstallLayout::of_executable(launcher)
        .map(|layout| layout.tool(Tool::Editor))
        .ok_or_else(|| LauncherError::EditorNotFound(launcher.display().to_string()))?;
    if editor.is_file() {
        Ok(editor)
    } else {
        Err(LauncherError::EditorNotFound(editor.display().to_string()))
    }
}

pub(crate) fn bundled_editor_dotnet_dir(editor_executable: &Path) -> Option<PathBuf> {
    let executable_dir = editor_executable.parent()?;
    let candidate =
        if let Some(contents_dir) = bundled_macos_contents_dir_from_executable(editor_executable) {
            contents_dir.join("lib/dotnet")
        } else if executable_dir.file_name() == Some(std::ffi::OsStr::new("bin")) {
            executable_dir.parent()?.join("lib/dotnet")
        } else {
            return None;
        };

    Some(candidate)
}
