use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    bundle_artifacts_for_packages, editor_build_profile_root, editor_cargo_features_for_packages,
    load_editor_build_profile, managed_engine_package_defines, resolve_editor_build_profile,
    resolve_loaded_editor_build_profile, BundleArtifact, EditorBuildProfile,
    EditorPackageBuildManifest,
};

use super::file_ops::write_text_file;

pub(super) struct BundleBuildPlan {
    pub(super) manifest_path: PathBuf,
    pub(super) managed_defines: String,
    pub(super) cargo_features: Vec<String>,
    pub(super) artifacts: Vec<BundleArtifact>,
}

pub(super) fn prepare_bundle_plan(
    root: &Path,
    profile: &str,
    engine_profile: &str,
) -> Result<BundleBuildPlan, String> {
    let loaded = load_profile(root, engine_profile)?;
    let plan_dir = root.join("target/editor-build-plan").join(profile);
    let manifest_path = plan_dir.join("editor-package-build.json");
    let mode = loaded.profile.id.clone();
    let plan = match loaded.source {
        LoadedProfileSource::Named => {
            resolve_editor_build_profile(&editor_build_profile_root(root), &loaded.profile.id)
                .map_err(|err| err.to_string())?
        }
        LoadedProfileSource::Path => {
            resolve_loaded_editor_build_profile(loaded.profile).map_err(|err| err.to_string())?
        }
    };
    let manifest = EditorPackageBuildManifest::new(mode, &plan.packages);
    let manifest_text = serde_json::to_string_pretty(&manifest)
        .map_err(|err| format!("serialize editor package build manifest: {err}"))?;
    write_text_file(&manifest_path, &manifest_text)?;
    Ok(BundleBuildPlan {
        manifest_path,
        managed_defines: managed_engine_package_defines(&plan.packages),
        cargo_features: editor_cargo_features_for_packages(&plan.packages),
        artifacts: bundle_artifacts_for_packages(&plan.packages),
    })
}

#[derive(Clone, Copy)]
enum LoadedProfileSource {
    Named,
    Path,
}

struct LoadedProfile {
    source: LoadedProfileSource,
    profile: EditorBuildProfile,
}

fn load_profile(root: &Path, selection: &str) -> Result<LoadedProfile, String> {
    let selection = selection.trim();
    if selection.is_empty() {
        return Err("engine profile must not be empty".to_string());
    }

    let selection_path = Path::new(selection);
    if selection_path.is_absolute()
        || selection_path.extension().and_then(|ext| ext.to_str()) == Some("toml")
        || selection.contains('/')
    {
        let path = if selection_path.is_absolute() {
            selection_path.to_path_buf()
        } else {
            root.join(selection_path)
        };
        let profile = load_editor_build_profile(path).map_err(|err| err.to_string())?;
        return Ok(LoadedProfile {
            source: LoadedProfileSource::Path,
            profile,
        });
    }

    let profile = acacia_engine_packages::load_named_editor_build_profile(
        &editor_build_profile_root(root),
        selection,
    )
    .map_err(|err| err.to_string())?;
    Ok(LoadedProfile {
        source: LoadedProfileSource::Named,
        profile,
    })
}
