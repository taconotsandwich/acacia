use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages,
    feature_sync::resolve_editor_build_plan, managed_engine_package_defines,
};

use super::file_ops::write_text_file;

pub(super) struct BundleEditorPlan {
    pub(super) manifest_path: PathBuf,
    pub(super) managed_defines: String,
    pub(super) cargo_features: Vec<String>,
}

pub(super) fn prepare_bundle_editor_plan(
    root: &Path,
    profile: &str,
    engine_packages: &str,
) -> Result<BundleEditorPlan, String> {
    let plan_dir = root.join("target/editor-build-plan").join(profile);
    let manifest_path = plan_dir.join("editor-package-build.json");
    let plan = resolve_editor_build_plan(&editor_build_profile_root(root), engine_packages)?;
    let manifest_text = serde_json::to_string_pretty(&plan.manifest)
        .map_err(|err| format!("serialize editor package build manifest: {err}"))?;
    write_text_file(&manifest_path, &manifest_text)?;
    Ok(BundleEditorPlan {
        manifest_path,
        managed_defines: managed_engine_package_defines(&plan.packages),
        cargo_features: editor_cargo_features_for_packages(&plan.packages),
    })
}
