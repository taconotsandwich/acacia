use std::path::{Path, PathBuf};

use acacia_paths::install::InstallLayout;

#[cfg(test)]
#[path = "../../../acacia-engine-packages/src/tests/managed/test_fixture.rs"]
mod managed_engine_test_fixture;

pub(super) fn resolve_dotnet_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_DOTNET_DIR").map(PathBuf::from) {
        if is_editor_dotnet_dir(&path) {
            return Some(path);
        }
    }

    candidate_dotnet_dirs()
        .into_iter()
        .find(|path| is_editor_dotnet_dir(path))
}

/// Plugin assembly paths to load into the managed editor session, in order.
/// `extra_assembly` is appended after the env-configured list so a caller can
/// add the open project's own freshly-built script assembly (once it exists)
/// without disturbing `ACACIA_EDITOR_PLUGIN_ASSEMBLIES`-configured plugins --
/// this is what lets an `EditorPlugin` subclass authored in project scripts
/// register Managed-menu items once Build Scripts has run (see
/// `reload_managed_editor_declarations_after_build`).
pub(super) fn editor_plugin_paths(extra_assembly: Option<&Path>) -> Vec<String> {
    let mut paths: Vec<String> = std::env::var_os("ACACIA_EDITOR_PLUGIN_ASSEMBLIES")
        .map(|value| {
            std::env::split_paths(&value)
                .map(|path| path.to_string_lossy().to_string())
                .filter(|path| !path.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    if let Some(path) = extra_assembly {
        if path.is_file() {
            paths.push(path.to_string_lossy().to_string());
        }
    }
    paths
}

/// An install loads only the editor assemblies it ships; only an editor run
/// out of cargo output looks in the working directory's build output.
fn candidate_dotnet_dirs() -> Vec<PathBuf> {
    if let Some(bundle) = InstallLayout::current()
        .as_ref()
        .and_then(InstallLayout::bundle)
    {
        return vec![bundle.dotnet_dir()];
    }
    let mut candidates = Vec::new();
    if let Ok(current_dir) = std::env::current_dir() {
        candidates.push(current_dir.join("target/dev-app.noindex/acacia.app/Contents/lib/dotnet"));
        candidates.push(current_dir.join("target/dotnet/bin/Acacia.Editor/Debug/net10.0"));
    }
    candidates
}

fn is_editor_dotnet_dir(path: &Path) -> bool {
    path.join("Acacia.Editor.dll").is_file()
        && path.join("Acacia.Editor.runtimeconfig.json").is_file()
        && acacia_engine_packages::is_editor_managed_engine_assembly(
            &path.join("Acacia.Engine.dll"),
        )
}

#[cfg(test)]
#[path = "../tests/managed_editor/paths/mod.rs"]
mod tests;
