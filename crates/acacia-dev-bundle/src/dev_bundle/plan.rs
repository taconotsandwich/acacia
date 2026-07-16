use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    bundle_artifacts_for_packages, catalog, editor_build_profile_root,
    editor_cargo_features_for_packages, list_editor_build_profiles, managed_engine_package_defines,
    package_spec, resolve_editor_build_profile, resolve_editor_engine_packages, BundleArtifact,
    EditorBuildPlan, EditorBuildProfileError, EditorPackageBuildManifest, EnginePackageKind,
    ResolvedEnginePackages,
};

use super::file_ops::write_text_file;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildSelectorSource {
    Profile,
    Package,
}

impl BuildSelectorSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::Package => "package",
        }
    }
}

pub(super) struct BundleBuildPlan {
    pub(super) manifest_path: PathBuf,
    pub(super) managed_defines: String,
    pub(super) cargo_features: Vec<String>,
    pub(super) artifacts: Vec<BundleArtifact>,
    pub(super) selector_source: BuildSelectorSource,
    pub(super) canonical_selector: String,
    pub(super) resolved_packages: Vec<String>,
}

#[derive(Debug)]
struct ResolvedBundleSelector {
    source: BuildSelectorSource,
    canonical_selector: String,
    plan: EditorBuildPlan,
}

pub(super) fn prepare_bundle_plan(
    root: &Path,
    profile: &str,
    selector: &str,
) -> Result<BundleBuildPlan, String> {
    let editor_profile_root = editor_build_profile_root(root);
    let selection = resolve_bundle_selector(&editor_profile_root, selector)?;
    let plan = selection.plan;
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
        selector_source: selection.source,
        canonical_selector: selection.canonical_selector,
        resolved_packages: plan.packages.enabled().to_vec(),
    })
}

fn resolve_bundle_selector(
    profile_root: &Path,
    selector: &str,
) -> Result<ResolvedBundleSelector, String> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Err("build selector must not be empty".to_string());
    }

    match resolve_editor_build_profile(profile_root, selector) {
        Ok(resolved) => {
            let mode = resolved.profile.id.clone();
            let profile_name = Some(resolved.profile.name.clone());
            return Ok(ResolvedBundleSelector {
                source: BuildSelectorSource::Profile,
                canonical_selector: mode.clone(),
                plan: editor_plan(
                    BuildSelectorSource::Profile,
                    mode,
                    profile_name,
                    resolved.packages,
                ),
            });
        }
        Err(EditorBuildProfileError::MissingProfile(_)) => {}
        Err(err) => return Err(err.to_string()),
    }

    let Some(package) = package_for_selector(selector) else {
        return Err(unknown_selector_message(profile_root, selector));
    };
    let packages = if package.kind == EnginePackageKind::Required {
        resolve_editor_engine_packages(std::iter::empty::<&str>())
    } else {
        resolve_editor_engine_packages([package.id])
    }
    .map_err(|err| err.to_string())?;
    Ok(ResolvedBundleSelector {
        source: BuildSelectorSource::Package,
        canonical_selector: package.id.to_string(),
        plan: editor_plan(
            BuildSelectorSource::Package,
            "custom".to_string(),
            None,
            packages,
        ),
    })
}

fn package_for_selector(
    selector: &str,
) -> Option<&'static acacia_engine_packages::EnginePackageSpec> {
    package_spec(selector).or_else(|| {
        if selector.starts_with("acacia-") {
            None
        } else {
            package_spec(&format!("acacia-{selector}"))
        }
    })
}

fn editor_plan(
    source: BuildSelectorSource,
    mode: String,
    profile_name: Option<String>,
    packages: ResolvedEnginePackages,
) -> EditorBuildPlan {
    EditorBuildPlan {
        source: source.as_str().to_string(),
        mode: mode.clone(),
        profile_name,
        bundle_artifacts: bundle_artifacts_for_packages(&packages),
        manifest: EditorPackageBuildManifest::new(mode, &packages),
        packages,
    }
}

fn unknown_selector_message(profile_root: &Path, selector: &str) -> String {
    let profiles = list_editor_build_profiles(profile_root)
        .map(|profiles| {
            profiles
                .into_iter()
                .map(|profile| profile.id)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_else(|_| "<unavailable>".to_string());
    let packages = catalog()
        .iter()
        .map(|package| package.id.strip_prefix("acacia-").unwrap_or(package.id))
        .collect::<Vec<_>>()
        .join(", ");
    format!("unknown build selector '{selector}'; profiles: {profiles}; packages: {packages}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_profile_root() -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        editor_build_profile_root(&root)
    }

    #[test]
    fn exact_profile_wins_before_short_package_fallback() {
        let selection = resolve_bundle_selector(&workspace_profile_root(), "core").unwrap();
        let plan = selection.plan;

        assert_eq!(selection.source, BuildSelectorSource::Profile);
        assert_eq!(selection.canonical_selector, "core");
        assert_eq!(plan.source, "profile");
        assert_eq!(plan.mode, "core");
        assert_eq!(plan.profile_name.as_deref(), Some("Core"));
    }

    #[test]
    fn short_package_selector_uses_minimal_transitive_closure() {
        let selection = resolve_bundle_selector(&workspace_profile_root(), "ui").unwrap();
        let plan = selection.plan;

        assert_eq!(selection.source, BuildSelectorSource::Package);
        assert_eq!(selection.canonical_selector, "acacia-ui");
        assert_eq!(plan.source, "package");
        assert_eq!(plan.mode, "custom");
        assert_eq!(plan.packages.requested(), &["acacia-ui".to_string()]);
        assert_eq!(
            plan.packages.enabled(),
            &[
                "acacia-core".to_string(),
                "acacia-input".to_string(),
                "acacia-render".to_string(),
                "acacia-ui".to_string(),
                "acacia-window".to_string(),
            ]
        );
        assert!(!plan.packages.contains("acacia-editor"));
    }

    #[test]
    fn canonical_package_selector_is_accepted() {
        let short = resolve_bundle_selector(&workspace_profile_root(), "ui").unwrap();
        let canonical = resolve_bundle_selector(&workspace_profile_root(), "acacia-ui").unwrap();

        assert_eq!(short.canonical_selector, canonical.canonical_selector);
        assert_eq!(short.plan.packages, canonical.plan.packages);
    }

    #[test]
    fn required_package_is_a_valid_fallback_without_a_matching_profile() {
        let temp = tempfile::tempdir().unwrap();

        let selection = resolve_bundle_selector(temp.path(), "core").unwrap();
        let plan = selection.plan;

        assert_eq!(selection.source, BuildSelectorSource::Package);
        assert_eq!(selection.canonical_selector, "acacia-core");
        assert_eq!(plan.source, "package");
        assert_eq!(plan.packages.enabled(), &["acacia-core".to_string()]);
    }

    #[test]
    fn unknown_selector_lists_profiles_and_packages() {
        let err = resolve_bundle_selector(&workspace_profile_root(), "not-real").unwrap_err();

        assert!(err.contains("unknown build selector 'not-real'"));
        assert!(err.contains("profiles:"));
        assert!(err.contains("full"));
        assert!(err.contains("packages:"));
        assert!(err.contains("ui"));
    }
}
