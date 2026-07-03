use std::path::Path;

use crate::{
    package_spec, resolve_custom_editor_build_packages, resolve_editor_build_profile,
    EditorPackageBuildManifest, ResolvedEnginePackages,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorBuildPlan {
    pub source: String,
    pub mode: String,
    pub profile_name: Option<String>,
    pub packages: ResolvedEnginePackages,
    pub manifest: EditorPackageBuildManifest,
}

pub fn resolve_editor_build_plan(
    profile_root: &Path,
    selection: &str,
) -> Result<EditorBuildPlan, String> {
    let selection = selection.trim();
    if selection.is_empty() {
        return Err("editor build package selection must not be empty".to_string());
    }

    let (source, mode, profile_name, packages) =
        if selection.contains(',') || package_spec(selection).is_some() {
            let requested = selection
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>();
            if requested.is_empty() {
                return Err(
                    "custom editor package selection must name at least one package".to_string(),
                );
            }
            let packages =
                resolve_custom_editor_build_packages(requested).map_err(|err| err.to_string())?;
            ("custom".to_string(), "custom".to_string(), None, packages)
        } else {
            let resolved = resolve_editor_build_profile(profile_root, selection)
                .map_err(|err| err.to_string())?;
            (
                "profile".to_string(),
                resolved.profile.id,
                Some(resolved.profile.name),
                resolved.packages,
            )
        };

    let manifest = EditorPackageBuildManifest::new(mode.clone(), &packages);
    Ok(EditorBuildPlan {
        source,
        mode,
        profile_name,
        packages,
        manifest,
    })
}
