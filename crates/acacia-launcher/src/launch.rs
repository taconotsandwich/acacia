use super::lifecycle::sanitize_filename;
use super::project::mark_recent;
use super::*;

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
    for path in editor_package_manifest_candidates_from_executable(executable) {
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
    let editor = bundle_path
        .join("Contents/MacOS")
        .join(editor_binary_name());
    editor.is_file().then_some(editor)
}

pub(crate) fn resolve_editor_executable_from_launcher_path(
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

pub(crate) fn bundled_editor_dotnet_dir(editor_executable: &Path) -> Option<PathBuf> {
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
