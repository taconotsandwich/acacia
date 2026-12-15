use super::super::registry::BenchmarkTarget;
use acacia_engine_packages::{
    CargoFeatureContext, EnginePackageKind, ResolvedEnginePackages, cargo_feature_context_for_crate,
    cargo_features_for_package, catalog, editor_build_profile_root, generated_default_cargo_features_for_context,
    resolve_editor_build_plan, resolve_engine_packages, scoped_cargo_features,
};
use std::{collections::BTreeSet, path::Path};

/// Engine package selection requested via `--engine-profile`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::bench) struct SelectedEngineProfile {
    pub selector: String,
    pub packages: ResolvedEnginePackages,
}

/// Resolved host context and enabled engine packages for one Cargo benchmark target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::bench) struct TargetCargoProfile {
    pub context: CargoFeatureContext,
    pub packages: ResolvedEnginePackages,
}

/// Cargo feature flags produced for one benchmark target build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::bench) struct CargoFeatureArgs {
    pub no_default_features: bool,
    pub features: Vec<String>,
}

/// Resolves an explicit `--engine-profile` selector using the editor build-plan resolver.
pub(in crate::bench) fn resolve_requested(
    root: &Path,
    selector: Option<&str>,
) -> Result<Option<SelectedEngineProfile>, String> {
    let Some(selector) = selector else {
        return Ok(None);
    };
    let profile_root = editor_build_profile_root(root);
    let plan = resolve_editor_build_plan(&profile_root, selector).map_err(|error| error.to_string())?;
    Ok(Some(SelectedEngineProfile {
        selector: selector.to_owned(),
        packages: plan.packages,
    }))
}

/// Resolves the scoped host context and enabled packages for `target`.
///
/// Returns `None` when `target`'s package has no engine-package-scoped `default` feature.
pub(in crate::bench) fn resolve_target(
    target: &BenchmarkTarget,
    selected: Option<&SelectedEngineProfile>,
) -> Result<Option<TargetCargoProfile>, String> {
    let Some(context) = scoped_host_context(target) else {
        return Ok(None);
    };
    let required = target_required_packages(target, context)?;
    let packages = match selected {
        Some(profile) => {
            let missing = required
                .enabled()
                .iter()
                .filter(|id| !profile.packages.contains(id))
                .cloned()
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                return Err(format!(
                    "{}: engine profile '{}' lacks required packages: {}",
                    target.id,
                    profile.selector,
                    missing.join(", ")
                ));
            }
            profile.packages.clone()
        }
        None => required,
    };
    Ok(Some(TargetCargoProfile { context, packages }))
}

/// Builds `--no-default-features` and `--features` arguments for a Cargo benchmark target.
pub(in crate::bench) fn cargo_feature_args(
    target: &BenchmarkTarget,
    profile: Option<&TargetCargoProfile>,
) -> CargoFeatureArgs {
    let mut features = Vec::new();
    let no_default_features = if let Some(profile) = profile {
        features.extend(scoped_cargo_features(profile.context, &profile.packages));
        true
    } else {
        false
    };
    for feature in super::cargo_features(target) {
        if !features.contains(&feature) {
            features.push(feature);
        }
    }
    CargoFeatureArgs {
        no_default_features,
        features,
    }
}

fn scoped_host_context(target: &BenchmarkTarget) -> Option<CargoFeatureContext> {
    target
        .package
        .as_deref()
        .and_then(cargo_feature_context_for_crate)
        .filter(|&context| generated_default_cargo_features_for_context(context).is_some())
}

fn target_required_packages(
    target: &BenchmarkTarget,
    context: CargoFeatureContext,
) -> Result<ResolvedEnginePackages, String> {
    let activated = activated_local_features(target);
    let requested = catalog()
        .iter()
        .filter(|spec| spec.kind == EnginePackageKind::Optional)
        .filter(|spec| {
            let features = cargo_features_for_package(context, spec.id);
            !features.is_empty() && features.iter().all(|feature| activated.contains(*feature))
        })
        .map(|spec| spec.id);
    resolve_engine_packages(requested)
        .map_err(|error| format!("{}: resolve required engine packages: {error}", target.id))
}

fn activated_local_features(target: &BenchmarkTarget) -> BTreeSet<String> {
    let mut activated = BTreeSet::new();
    let mut pending = target.features.clone();
    while let Some(feature) = pending.pop() {
        if !activated.insert(feature.clone()) {
            continue;
        }
        if let Some(entries) = target.package_features.get(&feature) {
            pending.extend(entries.iter().cloned());
        }
    }
    activated
}

#[cfg(test)]
#[path = "../../tests/bench/prepare/profile.rs"]
mod tests;
