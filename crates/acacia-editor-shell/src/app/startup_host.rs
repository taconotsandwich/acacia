use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_host::project_init::{empty_editor, open_project};
use acacia_paths::bundle::bundled_macos_contents_dir_from_executable;

use super::startup_report::report_startup_failed;

pub(super) fn build_startup_editor(
    project_root: &Path,
    strict: bool,
) -> Result<(EditorHost, EditorSession), Box<dyn std::error::Error>> {
    match open_project(project_root) {
        Ok(editor) => Ok(editor),
        Err(err) if strict => Err(err),
        Err(err) => {
            // The shell still comes up so the user can see and fix the broken
            // project, which is exactly why the launcher cannot read a window
            // as a successful open: it has to be told the world never loaded.
            report_startup_failed(&err.to_string());
            let (host, mut session) = empty_editor()?;
            session.push_console_entry(ConsoleEntry::error(
                format!("Startup project failed to load: {err}"),
                "project",
            ));
            Ok((host, session))
        }
    }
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

    if let Some(contents_dir) = bundled_macos_contents_dir_from_executable(current_exe) {
        return Some(contents_dir.join("Resources/samples/sample-3d-minimal"));
    }

    if executable_dir.file_name() == Some(std::ffi::OsStr::new("bin")) {
        return Some(
            executable_dir
                .parent()?
                .join("resources/samples/sample-3d-minimal"),
        );
    }

    None
}

fn workspace_default_project_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/sample-3d-minimal")
}

#[cfg(test)]
#[path = "../tests/app/startup_host/mod.rs"]
mod tests;
