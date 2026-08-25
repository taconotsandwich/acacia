use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    editor_package_manifest_candidates_from_executable, parse_editor_package_build_manifest_v1,
    EditorPackageBuildManifest, EDITOR_BUILD_MANIFEST_FILE,
};
use acacia_project::manifest::ProjectManifest;

use super::bundle_paths::outer_macos_contents_dir_from_helper_executable;

pub(super) fn validate_startup_editor_package_support(project_root: &Path) -> Result<(), String> {
    let Some(manifest) = startup_editor_package_manifest()? else {
        return Ok(());
    };
    let missing = missing_editor_packages_for_project(&manifest, project_root)?;
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "project requires packages unsupported by this editor build ({}): {}",
            manifest.mode,
            missing.join(", ")
        ))
    }
}

fn startup_editor_package_manifest() -> Result<Option<EditorPackageBuildManifest>, String> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_PACKAGE_MANIFEST").map(PathBuf::from) {
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("read {}: {err}", path.display()))?;
        let manifest = parse_editor_package_build_manifest_v1(&text)
            .map_err(|err| format!("parse {}: {err}", path.display()))?;
        return Ok(Some(manifest));
    }

    let executable = std::env::current_exe()
        .map_err(|err| format!("resolve current editor executable: {err}"))?;
    for path in startup_editor_package_manifest_candidates(&executable) {
        if path.exists() {
            let text = std::fs::read_to_string(&path)
                .map_err(|err| format!("read {}: {err}", path.display()))?;
            let manifest = parse_editor_package_build_manifest_v1(&text)
                .map_err(|err| format!("parse {}: {err}", path.display()))?;
            return Ok(Some(manifest));
        }
    }
    Ok(None)
}

fn startup_editor_package_manifest_candidates(executable: &Path) -> Vec<PathBuf> {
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
    candidates
}

pub(super) fn missing_editor_packages_for_project(
    manifest: &EditorPackageBuildManifest,
    project_root: &Path,
) -> Result<Vec<String>, String> {
    let project_manifest = ProjectManifest::load(project_root)
        .map_err(|err| format!("load project manifest at {}: {err}", project_root.display()))?;
    let packages = project_manifest
        .resolve_engine_packages()
        .map_err(|err| format!("resolve project engine packages: {err}"))?;
    Ok(manifest.missing_packages(&packages))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_app_manifest_candidates_start_at_outer_resources() {
        let executable = Path::new(
            "/Applications/Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-shell",
        );

        assert_eq!(
            startup_editor_package_manifest_candidates(executable).first(),
            Some(&PathBuf::from(
                "/Applications/Acacia.app/Contents/Resources/editor-package-build.json"
            ))
        );
    }
}
