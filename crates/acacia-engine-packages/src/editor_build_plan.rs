use std::path::Path;

use crate::profiles::resolve_loaded_editor_build_profile;
use crate::{
    BundleArtifact, EditorBuildProfileError, EditorPackageBuildManifest, ResolvedEnginePackages,
    bundle_artifacts_for_packages, load_editor_build_profile, package_spec, resolve_custom_editor_build_packages,
    resolve_editor_build_profile,
};

#[derive(Debug, thiserror::Error)]
pub enum EditorBuildPlanError {
    #[error("editor build package selection must not be empty")]
    EmptySelection,
    #[error("custom editor package selection must name at least one package")]
    EmptyCustomSelection,
    #[error(transparent)]
    Profile(#[from] EditorBuildProfileError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorBuildPlan {
    pub source: String,
    pub mode: String,
    pub profile_name: Option<String>,
    pub packages: ResolvedEnginePackages,
    pub bundle_artifacts: Vec<BundleArtifact>,
    pub manifest: EditorPackageBuildManifest,
}

pub fn resolve_editor_build_plan(
    profile_root: &Path,
    selection: &str,
) -> Result<EditorBuildPlan, EditorBuildPlanError> {
    let selection = selection.trim();
    if selection.is_empty() {
        return Err(EditorBuildPlanError::EmptySelection);
    }

    let selection_path = Path::new(selection);
    let (source, mode, profile_name, packages) = if selection_path.is_absolute()
        || selection_path.extension().and_then(|ext| ext.to_str()) == Some("toml")
        || selection.contains('/')
    {
        let profile = load_editor_build_profile(selection_path)?;
        let resolved = resolve_loaded_editor_build_profile(profile)?;
        (
            "profile".to_string(),
            resolved.profile.id,
            Some(resolved.profile.name),
            resolved.packages,
        )
    } else if selection.contains(',') || package_spec(selection).is_some() {
        let requested = selection
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        if requested.is_empty() {
            return Err(EditorBuildPlanError::EmptyCustomSelection);
        }
        let packages = resolve_custom_editor_build_packages(requested)?;
        ("custom".to_string(), "custom".to_string(), None, packages)
    } else {
        let resolved = resolve_editor_build_profile(profile_root, selection)?;
        (
            "profile".to_string(),
            resolved.profile.id,
            Some(resolved.profile.name),
            resolved.packages,
        )
    };

    let manifest = EditorPackageBuildManifest::new(mode.clone(), &packages);
    let bundle_artifacts = bundle_artifacts_for_packages(&packages);
    Ok(EditorBuildPlan {
        source,
        mode,
        profile_name,
        packages,
        bundle_artifacts,
        manifest,
    })
}
