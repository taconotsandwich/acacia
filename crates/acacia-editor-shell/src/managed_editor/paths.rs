use std::path::{Path, PathBuf};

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

fn candidate_dotnet_dirs() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(macos_dir) = current_exe.parent() {
            if let Some(contents_dir) = macos_dir.parent() {
                candidates.push(contents_dir.join("lib/dotnet"));
            }
        }
    }
    if let Ok(current_dir) = std::env::current_dir() {
        candidates.push(current_dir.join("target/dev-app/acacia.app/Contents/lib/dotnet"));
        candidates.push(current_dir.join("dotnet/Acacia/Editor/bin/Debug/net10.0"));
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
mod tests {
    use super::*;

    #[test]
    fn accepts_editor_dir_with_exact_managed_engine_identity() {
        let temp = tempfile::tempdir().expect("create editor dotnet fixture");
        write_editor_shell_files(temp.path());
        std::fs::write(
            temp.path().join("Acacia.Engine.dll"),
            managed_engine_test_fixture::editor_managed_engine_fixture(),
        )
        .expect("write editor engine fixture");

        assert!(is_editor_dotnet_dir(temp.path()));
    }

    #[test]
    fn rejects_editor_dir_with_plausible_non_editor_engine() {
        let temp = tempfile::tempdir().expect("create poisoned dotnet fixture");
        write_editor_shell_files(temp.path());
        std::fs::write(
            temp.path().join("Acacia.Engine.dll"),
            managed_engine_test_fixture::managed_pe_fixture(
                "Acacia.Engine",
                Some(("Acacia.Engine", "RuntimeBridge")),
            ),
        )
        .expect("write non-editor engine fixture");

        assert!(!is_editor_dotnet_dir(temp.path()));
    }

    #[test]
    fn rejects_marker_text_disguised_as_managed_engine() {
        let temp = tempfile::tempdir().expect("create fake dotnet fixture");
        write_editor_shell_files(temp.path());
        std::fs::write(
            temp.path().join("Acacia.Engine.dll"),
            b"MZ PE BSJB Acacia.Engine ReloadBridge",
        )
        .expect("write marker-only engine fixture");

        assert!(!is_editor_dotnet_dir(temp.path()));
    }

    fn write_editor_shell_files(path: &Path) {
        std::fs::write(path.join("Acacia.Editor.dll"), b"editor")
            .expect("write editor assembly marker");
        std::fs::write(path.join("Acacia.Editor.runtimeconfig.json"), b"{}")
            .expect("write editor runtime config");
    }
}
