use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    bundle_artifacts_for_packages, editor_build_profile_root, editor_cargo_features_for_packages,
    managed_engine_package_defines, resolve_editor_build_plan, BundleArtifact,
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
    let editor_profile_root = editor_build_profile_root(root);
    let plan = resolve_editor_build_plan(&editor_profile_root, engine_profile)?;
    let plan_dir = root.join("target/editor-build-plan").join(profile);
    let manifest_path = plan_dir.join("editor-package-build.json");
    let manifest = EditorPackageBuildManifest::new(plan.mode.clone(), &plan.packages);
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
