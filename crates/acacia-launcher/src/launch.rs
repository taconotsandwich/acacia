use std::io::{Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

use super::lifecycle::sanitize_filename;
use super::project::mark_recent;
use super::*;

// Keep in sync with `macos_editor_helper_app_path` and
// `macos_editor_helper_executable_path` in acacia-dev-bundle's staging code.
pub(crate) const MACOS_EDITOR_HELPER_EXECUTABLE_RELATIVE_PATH: &str =
    "Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS/acacia-editor-shell";

// Keep in sync with `EDITOR_READY_LINE_PREFIX` in
// crates/acacia-editor-shell/src/app/startup_report.rs, which writes these lines.
const EDITOR_READY_LINE_PREFIX: &str = "ACACIA_EDITOR_READY";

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
    let verdict = line.trim().strip_prefix(EDITOR_READY_LINE_PREFIX)?.trim();
    let (kind, reason) = verdict
        .split_once(char::is_whitespace)
        .unwrap_or((verdict, ""));
    match kind {
        "ok" => Some(EditorStartup::Ready),
        "failed" => Some(EditorStartup::Failed(match reason.trim() {
            "" => "the editor reported no reason".to_string(),
            reason => reason.to_string(),
        })),
        _ => None,
    }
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

pub(crate) fn resolve_editor_executable_from_launch_paths(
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

    let helper_editor = bundle_path.join(MACOS_EDITOR_HELPER_EXECUTABLE_RELATIVE_PATH);
    if helper_editor.is_file() {
        return Some(helper_editor);
    }

    let editor = bundle_path
        .join("Contents/MacOS")
        .join(editor_binary_name());
    editor.is_file().then_some(editor)
}

pub(crate) fn resolve_editor_executable_from_launcher_path(
    launcher_exe: &Path,
) -> Result<PathBuf, LauncherError> {
    let mut checked = Vec::new();

    if let Some(contents_dir) = macos_contents_dir_from_executable(launcher_exe) {
        if let Some(app_dir) = contents_dir.parent() {
            let editor = app_dir.join(MACOS_EDITOR_HELPER_EXECUTABLE_RELATIVE_PATH);
            checked.push(editor.clone());
            if editor.is_file() {
                return Ok(editor);
            }
        }
    }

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

fn macos_contents_dir_from_executable(executable: &Path) -> Option<&Path> {
    let executable_dir = executable.parent()?;
    if executable_dir.file_name() != Some(std::ffi::OsStr::new("MacOS")) {
        return None;
    }

    let contents_dir = executable_dir.parent()?;
    let app_dir = contents_dir.parent()?;
    (contents_dir.file_name() == Some(std::ffi::OsStr::new("Contents"))
        && app_dir.extension() == Some(std::ffi::OsStr::new("app")))
    .then_some(contents_dir)
}

fn outer_macos_contents_dir_from_helper_executable(executable: &Path) -> Option<&Path> {
    let helper_contents_dir = macos_contents_dir_from_executable(executable)?;
    let helper_app_dir = helper_contents_dir.parent()?;
    let helpers_dir = helper_app_dir.parent()?;
    let library_dir = helpers_dir.parent()?;
    let outer_contents_dir = library_dir.parent()?;
    let outer_app_dir = outer_contents_dir.parent()?;

    (helpers_dir.file_name() == Some(std::ffi::OsStr::new("Helpers"))
        && library_dir.file_name() == Some(std::ffi::OsStr::new("Library"))
        && outer_contents_dir.file_name() == Some(std::ffi::OsStr::new("Contents"))
        && outer_app_dir.extension() == Some(std::ffi::OsStr::new("app")))
    .then_some(outer_contents_dir)
}

fn bundled_macos_contents_dir_from_executable(executable: &Path) -> Option<&Path> {
    outer_macos_contents_dir_from_helper_executable(executable)
        .or_else(|| macos_contents_dir_from_executable(executable))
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
