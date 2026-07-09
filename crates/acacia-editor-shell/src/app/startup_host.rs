use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorService;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_manifest::{build_builtin_manifest, build_builtin_manifest_for_packages};

use super::project_settings::project_settings_categories;

pub(super) fn build_startup_host(
    project_root: &Path,
    strict: bool,
) -> Result<EditorHost, Box<dyn std::error::Error>> {
    match build_host(project_root) {
        Ok(host) => Ok(host),
        Err(err) if strict => Err(err),
        Err(err) => {
            let mut host = EditorHost::with_service(EditorService::new());
            host.set_component_manifest_resolver(resolve_component_manifest_for_project);
            host.set_component_manifest(build_builtin_manifest());
            host.service_mut().push_console_entry(ConsoleEntry::error(
                format!("Startup project failed to load: {err}"),
                "project",
            ));
            Ok(host)
        }
    }
}

/// Build the in-process editor host from the startup project. The built-in
/// component manifest is injected after construction so the inspector renders
/// typed component rows, and it is re-applied by the host across project
/// open/create. Opening is read-only display; the world is never saved.
fn build_host(project_root: &Path) -> Result<EditorHost, Box<dyn std::error::Error>> {
    let (service, _info) = EditorService::open_project(project_root).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!(
                "could not open editor project at {}: {err}",
                project_root.display()
            ),
        )
    })?;
    let service = service.with_settings_categories(project_settings_categories());
    let mut host = EditorHost::with_service(service);
    host.set_component_manifest_resolver(resolve_component_manifest_for_project);
    host.set_component_manifest(resolve_component_manifest_for_project(project_root)?);
    Ok(host)
}

fn resolve_component_manifest_for_project(
    project_root: &Path,
) -> Result<acacia_api_desc::DescriptorManifest, String> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .map_err(|err| err.to_string())?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| err.to_string())?;
    Ok(build_builtin_manifest_for_packages(&packages))
}

/// Resolve the startup project. A positional CLI path wins for direct shell
/// launches; `ACACIA_EDITOR_PROJECT` remains the explicit launch setting used
/// by the launcher and "open in new window". Without either, the shell opens
/// the bundled default sample relative to this crate's manifest dir.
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
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/scaffold-project")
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
}
