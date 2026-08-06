use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_manifest::{build_builtin_manifest, build_builtin_manifest_for_packages};
use acacia_editor_runtime::NativeScriptManifestRefresh;

use super::project_settings::project_settings_categories;

pub(super) fn build_startup_editor(
    project_root: &Path,
    strict: bool,
) -> Result<(EditorHost, EditorSession), Box<dyn std::error::Error>> {
    match build_editor(project_root) {
        Ok(editor) => Ok(editor),
        Err(err) if strict => Err(err),
        Err(err) => {
            let mut session = EditorSession::new();
            session.set_component_manifest_resolver(resolve_component_manifest_for_project);
            session.set_component_manifest(build_builtin_manifest()?);
            session.push_console_entry(ConsoleEntry::error(
                format!("Startup project failed to load: {err}"),
                "project",
            ));
            Ok((EditorHost::new(), session))
        }
    }
}

/// Build the in-process editor host from the startup project. The built-in
/// component manifest is injected after construction so the inspector renders
/// typed component rows, and it is re-applied by the host across project
/// open/create. Opening is read-only display; the world is never saved.
fn build_editor(
    project_root: &Path,
) -> Result<(EditorHost, EditorSession), Box<dyn std::error::Error>> {
    // A project's Rust scripts reach the inspector through the native behaviour
    // manifest, so rewrite it from the plugin dylibs on disk before the open reads
    // it. This loads project code into the editor process - the same trust level as
    // entering play - which is why it is a host decision and never part of opening
    // a project (a recent-projects scan opens projects too, and must not run their
    // code). Nothing is compiled here: an unbuilt plugin simply keeps the manifest
    // it already had.
    let refresh = acacia_editor_runtime::refresh_native_script_manifest(project_root);
    let (session, _info) = EditorSession::open_project(project_root).map_err(|err| {
        std::io::Error::other(format!(
            "could not open editor project at {}: {err}",
            project_root.display()
        ))
    })?;
    let mut session = session.with_settings_categories(project_settings_categories());
    report_native_script_refresh(&mut session, refresh);
    session.set_component_manifest_resolver(resolve_component_manifest_for_project);
    session.set_component_manifest(resolve_component_manifest_for_project(project_root)?);
    Ok((EditorHost::new(), session))
}

/// Console the outcome of the pre-open manifest refresh. Only a hard failure is a
/// warning: a project with no plugins, or with plugins nobody has built yet, is a
/// normal state the play flow already prompts about.
fn report_native_script_refresh(
    session: &mut EditorSession,
    refresh: Result<NativeScriptManifestRefresh, String>,
) {
    match refresh {
        Ok(NativeScriptManifestRefresh::NoPlugins)
        | Ok(NativeScriptManifestRefresh::Written { .. }) => {}
        Ok(NativeScriptManifestRefresh::NotBuilt { plugin }) => {
            session.push_console_entry(ConsoleEntry::info(
                format!(
                    "Rust plugin '{plugin}' is not built; its scripts stay out of the attach \
                     list until it is built."
                ),
                "scripting",
            ));
        }
        Err(error) => {
            session.push_console_entry(ConsoleEntry::warn(
                format!("Rust script manifest refresh failed: {error}"),
                "scripting",
            ));
        }
    }
}

fn resolve_component_manifest_for_project(
    project_root: &Path,
) -> Result<acacia_api_manifest::DescriptorManifest, String> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .map_err(|err| err.to_string())?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| err.to_string())?;
    build_builtin_manifest_for_packages(&packages).map_err(|error| error.to_string())
}

/// Resolve the startup project. A positional CLI path wins for direct shell
/// launches; `ACACIA_EDITOR_PROJECT` remains the explicit launch setting used
/// by the launcher and "open in new window". Without either, packaged shells
/// open their bundled sample and developer builds fall back to the workspace.
pub(super) fn startup_project_path() -> PathBuf {
    startup_project_path_from(
        std::env::args_os().skip(1),
        std::env::var_os("ACACIA_EDITOR_PROJECT"),
    )
}

fn startup_project_path_from(
    args: impl IntoIterator<Item = std::ffi::OsString>,
    env_project: Option<std::ffi::OsString>,
) -> PathBuf {
    positional_project_arg(args)
        .map(PathBuf::from)
        .or_else(|| env_project.map(PathBuf::from))
        .unwrap_or_else(default_project_path)
}

fn positional_project_arg(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Option<std::ffi::OsString> {
    let mut after_separator = false;
    for arg in args {
        if after_separator {
            return Some(arg);
        }
        if arg == "--" {
            after_separator = true;
            continue;
        }
        if arg.to_string_lossy().starts_with('-') {
            continue;
        }
        return Some(arg);
    }
    None
}

fn default_project_path() -> PathBuf {
    let current_exe = std::env::current_exe().ok();
    resolve_default_project_path_from_executable(
        current_exe.as_deref(),
        &workspace_default_project_path(),
    )
}

fn resolve_default_project_path_from_executable(
    current_exe: Option<&Path>,
    workspace_default: &Path,
) -> PathBuf {
    let canonical_exe = current_exe.and_then(|executable| executable.canonicalize().ok());
    resolve_default_project_path(
        current_exe,
        canonical_exe.as_deref(),
        workspace_default,
        |candidate| candidate.is_dir(),
    )
}

fn resolve_default_project_path(
    current_exe: Option<&Path>,
    canonical_exe: Option<&Path>,
    workspace_default: &Path,
    candidate_exists: impl Fn(&Path) -> bool,
) -> PathBuf {
    let direct_candidate = current_exe.and_then(packaged_default_project_path);
    let canonical_candidate = canonical_exe.and_then(packaged_default_project_path);

    if let Some(candidate) = direct_candidate
        .as_deref()
        .filter(|candidate| candidate_exists(candidate))
    {
        return candidate.to_path_buf();
    }
    if let Some(candidate) = canonical_candidate
        .as_deref()
        .filter(|candidate| candidate_exists(candidate))
    {
        return candidate.to_path_buf();
    }

    canonical_candidate
        .or(direct_candidate)
        .unwrap_or_else(|| workspace_default.to_path_buf())
}

fn packaged_default_project_path(current_exe: &Path) -> Option<PathBuf> {
    let executable_dir = current_exe.parent()?;

    if executable_dir.file_name() == Some(std::ffi::OsStr::new("MacOS")) {
        let contents_dir = executable_dir.parent()?;
        let app_dir = contents_dir.parent()?;
        if contents_dir.file_name() == Some(std::ffi::OsStr::new("Contents"))
            && app_dir.extension() == Some(std::ffi::OsStr::new("app"))
        {
            return Some(contents_dir.join("Resources/samples/3d-minimal"));
        }
    }

    if executable_dir.file_name() == Some(std::ffi::OsStr::new("bin")) {
        return Some(
            executable_dir
                .parent()?
                .join("resources/samples/3d-minimal"),
        );
    }

    None
}

fn workspace_default_project_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/3d-minimal")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_project_path_uses_positional_arg_before_env() {
        let resolved = startup_project_path_from(
            [std::ffi::OsString::from("/from/arg")],
            Some(std::ffi::OsString::from("/from/env")),
        );

        assert_eq!(resolved, PathBuf::from("/from/arg"));
    }

    #[test]
    fn startup_project_path_uses_env_when_no_positional_arg() {
        let resolved = startup_project_path_from([], Some(std::ffi::OsString::from("/from/env")));

        assert_eq!(resolved, PathBuf::from("/from/env"));
    }

    #[test]
    fn startup_project_path_ignores_dash_prefixed_launch_args() {
        let resolved = startup_project_path_from(
            [std::ffi::OsString::from("-psn_0_123")],
            Some(std::ffi::OsString::from("/from/env")),
        );

        assert_eq!(resolved, PathBuf::from("/from/env"));
    }

    #[test]
    fn packaged_default_resolves_from_macos_app_executable() {
        let workspace_default = Path::new("/workspace/samples/3d-minimal");
        let executable = Path::new("/Applications/Acacia.app/Contents/MacOS/acacia-editor-shell");

        assert_eq!(
            resolve_default_project_path(Some(executable), None, workspace_default, |_| true),
            PathBuf::from("/Applications/Acacia.app/Contents/Resources/samples/3d-minimal")
        );
    }

    #[test]
    fn packaged_default_resolves_from_linux_bin_executable() {
        let workspace_default = Path::new("/workspace/samples/3d-minimal");
        let executable = Path::new("/opt/acacia/bin/acacia-editor-shell");

        assert_eq!(
            resolve_default_project_path(Some(executable), None, workspace_default, |_| true),
            PathBuf::from("/opt/acacia/resources/samples/3d-minimal")
        );
    }

    #[test]
    fn packaged_default_uses_canonical_executable_for_install_symlink() {
        let workspace_default = Path::new("/workspace/samples/3d-minimal");
        let install_symlink = Path::new("/usr/local/bin/acacia-editor-shell");
        let canonical_executable = Path::new("/usr/local/share/acacia/bin/acacia-editor-shell");
        let canonical_project =
            PathBuf::from("/usr/local/share/acacia/resources/samples/3d-minimal");

        assert_eq!(
            resolve_default_project_path(
                Some(install_symlink),
                Some(canonical_executable),
                workspace_default,
                |candidate| candidate == canonical_project,
            ),
            canonical_project
        );
    }

    #[cfg(unix)]
    #[test]
    fn packaged_default_follows_an_install_profile_symlink() {
        let temp = tempfile::tempdir().unwrap();
        let installed_root = temp.path().join("share/acacia");
        let installed_executable = installed_root.join("bin/acacia-editor-shell");
        let installed_project = installed_root.join("resources/samples/3d-minimal");
        std::fs::create_dir_all(installed_executable.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&installed_project).unwrap();
        std::fs::write(&installed_executable, b"editor").unwrap();
        let installed_project = installed_project.canonicalize().unwrap();

        let convenience_executable = temp.path().join("bin/acacia-editor-shell");
        std::fs::create_dir_all(convenience_executable.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&installed_executable, &convenience_executable).unwrap();

        assert_eq!(
            resolve_default_project_path_from_executable(
                Some(&convenience_executable),
                Path::new("/workspace/samples/3d-minimal"),
            ),
            installed_project
        );
    }

    #[test]
    fn development_default_falls_back_to_workspace_sample() {
        let workspace_default = Path::new("/workspace/samples/3d-minimal");
        let executable = Path::new("/workspace/target/debug/acacia-editor-shell");

        assert_eq!(
            resolve_default_project_path(Some(executable), None, workspace_default, |_| false),
            workspace_default
        );
    }
}
