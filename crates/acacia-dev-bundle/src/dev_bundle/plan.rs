use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    BundleArtifact, CargoFeatureContext, EditorBuildPlan, EditorBuildProfileError, EditorPackageBuildManifest,
    EnginePackageKind, ResolvedEnginePackages, bundle_artifacts_for_packages, cargo_features_for_packages, catalog,
    editor_build_profile_root, editor_cargo_features_for_packages, list_editor_build_profiles,
    managed_engine_package_defines, package_spec, resolve_editor_build_plan, resolve_editor_build_profile,
    resolve_editor_engine_packages, scoped_cargo_features,
};

use acacia_project::manifest::BuildFeaturesSection;

use super::{BundleError, file_ops::write_text_file};

pub(super) const HEADED_APPS: [&str; 2] = ["acacia-editor", "acacia-launcher"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildSelectorSource {
    Profile,
    Package,
    Custom,
}

impl BuildSelectorSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::Package => "package",
            Self::Custom => "custom",
        }
    }
}

pub(super) struct BundleBuildPlan {
    pub(super) manifest_path: PathBuf,
    pub(super) managed_defines: String,
    pub(super) cargo_features: Vec<String>,
    pub(super) cli_features: Vec<String>,
    pub(super) play_child_features: Vec<String>,
    pub(super) import_features: Vec<String>,
    /// The `acacia-runtime` features of the selection, which the test
    /// runtime the bundle ships beside `Acacia.Testing` builds with.
    pub(super) runtime_features: Vec<String>,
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

/// Resolves `selector` against the engine source at `root` and writes the
/// editor package manifest under the engine output root `output`.
pub(super) fn prepare_bundle_plan(
    root: &Path,
    output: &Path,
    profile: &str,
    selector: &str,
) -> Result<BundleBuildPlan, BundleError> {
    let editor_profile_root = editor_build_profile_root(root);
    let selection = resolve_bundle_selector(&editor_profile_root, selector)?;
    let plan = selection.plan;
    let plan_dir = output.join("editor-build-plan").join(profile);
    let manifest_path = plan_dir.join("editor-package-build.json");
    let manifest = EditorPackageBuildManifest::new(plan.mode.clone(), &plan.packages);
    let manifest_text =
        serde_json::to_string_pretty(&manifest).map_err(|source| BundleError::SerializeManifest { source })?;
    write_text_file(&manifest_path, &manifest_text)?;
    Ok(BundleBuildPlan {
        manifest_path,
        managed_defines: managed_engine_package_defines(&plan.packages),
        cargo_features: editor_cargo_features_for_packages(&plan.packages),
        cli_features: cli_cargo_features_for_packages(&plan.packages),
        play_child_features: play_child_cargo_features_for_packages(&plan.packages),
        import_features: cargo_features_for_packages(CargoFeatureContext::Import, &plan.packages),
        runtime_features: cargo_features_for_packages(CargoFeatureContext::Runtime, &plan.packages),
        artifacts: bundle_artifacts_for_packages(&plan.packages),
        selector_source: selection.source,
        canonical_selector: selection.canonical_selector,
        resolved_packages: plan.packages.enabled().to_vec(),
    })
}

pub(super) fn cli_cargo_features_for_packages(packages: &ResolvedEnginePackages) -> Vec<String> {
    let mut features = scoped_cargo_features(CargoFeatureContext::Cli, packages);
    features.push("import".to_string());
    if packages.contains("acacia-editor") {
        features.push("editor".to_string());
    }
    features
}

pub(super) fn play_child_cargo_features_for_packages(packages: &ResolvedEnginePackages) -> Vec<String> {
    let mut features = scoped_cargo_features(CargoFeatureContext::PlayChild, packages);
    // The bundled child plays a client.
    features.push("presentation".to_string());
    features.extend(
        BuildFeaturesSection::default()
            .play_cargo_features()
            .into_iter()
            .map(|feature| format!("acacia-runtime/{feature}")),
    );
    features
}

/// Whether a selector still names a bundle this checkout can build; a slot
/// installed from an older checkout may name packages that are gone.
pub(crate) fn selector_is_current(root: &Path, selector: &str) -> bool {
    resolve_bundle_selector(&editor_build_profile_root(root), selector).is_ok()
}

fn resolve_bundle_selector(profile_root: &Path, selector: &str) -> Result<ResolvedBundleSelector, BundleError> {
    if selector.is_empty() {
        return Err(BundleError::EmptySelector);
    }

    let path = Path::new(selector);
    if path.is_absolute()
        || path.extension().and_then(|extension| extension.to_str()) == Some("toml")
        || selector.contains('/')
        || selector.contains(',')
    {
        let plan = resolve_editor_build_plan(profile_root, selector)?;
        let source = if plan.source == "profile" {
            BuildSelectorSource::Profile
        } else {
            BuildSelectorSource::Custom
        };
        return Ok(ResolvedBundleSelector {
            source,
            canonical_selector: if source == BuildSelectorSource::Profile {
                plan.mode.clone()
            } else {
                selector.to_string()
            },
            plan,
        });
    }

    match resolve_editor_build_profile(profile_root, selector) {
        Ok(resolved) => {
            let mode = resolved.profile.id.clone();
            let profile_name = Some(resolved.profile.name.clone());
            return Ok(ResolvedBundleSelector {
                source: BuildSelectorSource::Profile,
                canonical_selector: mode.clone(),
                plan: editor_plan(BuildSelectorSource::Profile, mode, profile_name, resolved.packages),
            });
        }
        Err(EditorBuildProfileError::MissingProfile(_)) => {}
        Err(err) => return Err(err.into()),
    }

    let Some(package) = package_for_selector(selector) else {
        return Err(unknown_selector_error(profile_root, selector));
    };
    let packages = if package.kind == EnginePackageKind::Required {
        resolve_editor_engine_packages(std::iter::empty::<&str>())
    } else {
        resolve_editor_engine_packages([package.id])
    }?;
    Ok(ResolvedBundleSelector {
        source: BuildSelectorSource::Package,
        canonical_selector: package.id.to_string(),
        plan: editor_plan(BuildSelectorSource::Package, "custom".to_string(), None, packages),
    })
}

fn package_for_selector(selector: &str) -> Option<&'static acacia_engine_packages::EnginePackageSpec> {
    package_spec(selector)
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

fn unknown_selector_error(profile_root: &Path, selector: &str) -> BundleError {
    let profiles = list_editor_build_profiles(profile_root)
        .ok()
        .map(|profiles| profiles.into_iter().map(|profile| profile.id).collect());
    let packages = catalog().iter().map(|package| package.id).collect();
    BundleError::UnknownSelector {
        selector: selector.to_owned(),
        profiles,
        packages,
    }
}

#[cfg(test)]
#[path = "../tests/dev_bundle/plan/mod.rs"]
mod tests;
