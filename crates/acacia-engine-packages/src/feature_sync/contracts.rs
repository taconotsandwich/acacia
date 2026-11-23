use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use crate::features::{features_of, package_requires_for_context};
use crate::{
    CargoFeatureContext, EDITOR_CORE_PACKAGE, EnginePackageKind, EnginePackageSpec, catalog,
    catalog_hash, editor_build_profile_root, editor_cargo_features_for_packages,
    generated_cargo_features_for_context, list_editor_build_profiles,
    managed_engine_package_define, managed_engine_package_defines, package_spec,
};

use super::cargo_manifest::{
    CargoDependencyInfo, CargoManifestInfo, read_cargo_dependencies, read_cargo_dependency_table,
    read_cargo_manifest_info, read_cargo_manifest_info_optional_features,
    read_target_feature_names,
};
use super::{
    ENGINE_PACKAGE_FEATURE_CONTEXTS, EnginePackageContextReport, resolve_editor_build_plan,
};

pub(super) fn cargo_dependency_entry_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let mut target_feature_cache = BTreeMap::<PathBuf, BTreeSet<String>>::new();

    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let manifest_path = root.join(context.manifest);
        let manifest = read_cargo_manifest_info(&manifest_path)?;
        for generated in generated_cargo_features_for_context(context.context) {
            for entry in &generated.entries {
                validate_generated_feature_entry(
                    &manifest_path,
                    &manifest,
                    &generated.name,
                    entry,
                    &mut target_feature_cache,
                    &mut mismatches,
                )?;
            }
        }
    }

    Ok(EnginePackageContextReport {
        name: "cargo-dependency-entries",
        manifest: root.join("crates"),
        mismatches,
    })
}

/// Whether a forward turns its dependency on by itself. Only a strong forward
/// to an optional dependency does: a weak forward waits for the dependency,
/// and a dependency the crate always has is on already.
pub(super) fn forward_activates(weak: bool, dependency: &CargoDependencyInfo) -> bool {
    !weak && dependency.optional
}

fn validate_generated_feature_entry(
    source_manifest: &Path,
    manifest: &CargoManifestInfo,
    feature: &str,
    entry: &str,
    target_feature_cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    if let Some(dep) = entry.strip_prefix("dep:") {
        match manifest
            .dependencies
            .get(dep)
            .or_else(|| manifest.build_dependencies.get(dep))
        {
            Some(info) if info.optional => {}
            Some(_) => mismatches.push(format!(
                "{} feature {feature} uses {entry}, but dependency {dep} is not optional",
                source_manifest.display()
            )),
            None => mismatches.push(format!(
                "{} feature {feature} uses {entry}, but dependency {dep} is not declared",
                source_manifest.display()
            )),
        }
        return Ok(());
    }

    if let Some((dep, dep_feature)) = entry.split_once('/') {
        let (dep, weak) = dep
            .strip_suffix('?')
            .map_or((dep, false), |dep| (dep, true));
        match manifest.dependencies.get(dep) {
            Some(info) => {
                if weak && !info.optional {
                    mismatches.push(format!(
                        "{} feature {feature} weak-forwards {entry}, but dependency {dep} is not optional",
                        source_manifest.display()
                    ));
                }
                if dep == "acacia-editor"
                    && forward_activates(weak, info)
                    && feature != "editor-package-acacia-editor"
                {
                    mismatches.push(format!(
                        "{} feature {feature} strongly enables acacia-editor through {entry}; use acacia-editor?/feature so the editor package remains optional",
                        source_manifest.display()
                    ));
                }
                if let Some(target_manifest) = &info.path {
                    let target_features =
                        read_target_feature_names(target_manifest, target_feature_cache)?;
                    if !target_features.contains(dep_feature) {
                        mismatches.push(format!(
                            "{} feature {feature} forwards {entry}, but {} has no feature {dep_feature}",
                            source_manifest.display(),
                            target_manifest.display()
                        ));
                    }
                }
            }
            None => mismatches.push(format!(
                "{} feature {feature} forwards {entry}, but dependency {dep} is not declared",
                source_manifest.display()
            )),
        }
        return Ok(());
    }

    if !manifest.features.contains_key(entry) {
        mismatches.push(format!(
            "{} feature {feature} includes local feature {entry}, but it is not declared",
            source_manifest.display()
        ));
    }
    Ok(())
}

pub(super) fn engine_dependency_model_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let package_ids = catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<BTreeSet<_>>();

    validate_catalog_requires_in_generated_features(&mut mismatches);
    validate_source_crate_dependencies_match_catalog(root, &package_ids, &mut mismatches)?;
    validate_activated_crate_dependencies_match_catalog(root, &package_ids, &mut mismatches)?;

    Ok(EnginePackageContextReport {
        name: "engine-dependency-model",
        manifest: root.join("crates/acacia-engine-packages/catalog/packages.toml"),
        mismatches,
    })
}

fn validate_catalog_requires_in_generated_features(mismatches: &mut Vec<String>) {
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let generated = generated_cargo_features_for_context(context.context)
            .into_iter()
            .map(|feature| {
                (
                    feature.name.to_string(),
                    feature.entries.iter().cloned().collect::<BTreeSet<_>>(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        for spec in catalog() {
            for feature in features_of(context.context, spec) {
                let Some(entries) = generated.get(*feature) else {
                    continue;
                };
                for required in package_requires_for_context(spec, context.context) {
                    let Some(required_spec) = package_spec(required) else {
                        continue;
                    };
                    for required_feature in features_of(context.context, required_spec) {
                        if !entries.contains(*required_feature) {
                            mismatches.push(format!(
                                "{} feature {feature} does not enable required package feature {required_feature}",
                                context.name
                            ));
                        }
                    }
                }
            }
        }
    }
}

fn validate_source_crate_dependencies_match_catalog(
    root: &Path,
    package_ids: &BTreeSet<&'static str>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    let owners = crate_ownership_map();
    for spec in catalog() {
        let manifest_path = root.join("crates").join(spec.id).join("Cargo.toml");
        if !manifest_path.exists() {
            continue;
        }
        let manifest = read_cargo_manifest_info_optional_features(&manifest_path)?;
        let mut allowed = package_dependency_closure(spec.id);
        allowed.insert(spec.id);
        let mut source_edges = BTreeSet::<String>::new();
        for (dependency, info) in &manifest.dependencies {
            if package_ids.contains(dependency.as_str()) && !info.optional {
                source_edges.insert(dependency.clone());
            }
        }
        if spec.id != "acacia-editor" {
            collect_default_activated_engine_dependencies(
                &manifest,
                package_ids,
                &mut source_edges,
            );
        }
        for dependency in source_edges {
            if engine_dependency_reachable(&dependency, &allowed, &owners) {
                continue;
            }
            mismatches.push(match owners.get(dependency.as_str()) {
                Some(target_owners) => format!(
                    "source crate {} depends on shared crate {dependency} (owned by {}), but no package reachable from {} owns {dependency}",
                    spec.id,
                    target_owners.join(", "),
                    spec.id
                ),
                None => format!(
                    "source crate {} depends on engine package {dependency}, but {dependency} is not in the catalog requires closure for {}",
                    spec.id, spec.id
                ),
            });
        }
    }
    Ok(())
}

mod activation;

#[cfg(test)]
pub(super) use activation::{
    CrateActivation, activated_crate_target, activated_engine_dependencies,
};
use activation::{
    collect_default_activated_engine_dependencies,
    validate_activated_crate_dependencies_match_catalog,
};

pub(super) fn package_dependency_closure(package_id: &str) -> BTreeSet<&'static str> {
    package_dependency_closure_with(package_id, |spec| spec.requires)
}

pub(super) fn package_dependency_closure_for_context(
    package_id: &str,
    context: CargoFeatureContext,
) -> BTreeSet<&'static str> {
    package_dependency_closure_with(package_id, |spec| {
        package_requires_for_context(spec, context)
    })
}

fn package_dependency_closure_with(
    package_id: &str,
    requirements: impl Fn(&EnginePackageSpec) -> &'static [&'static str],
) -> BTreeSet<&'static str> {
    let mut visited = BTreeSet::new();
    let mut stack = package_spec(package_id)
        .map(|spec| requirements(spec).to_vec())
        .unwrap_or_default();
    while let Some(required) = stack.pop() {
        if !visited.insert(required) {
            continue;
        }
        if let Some(spec) = package_spec(required) {
            stack.extend(requirements(spec).iter().copied());
        }
    }
    visited
}

/// The dependency tables a crate can hard-own another crate through. Cargo
/// builds dev-dependencies into every test of the crate and cannot make them
/// optional, so they count like normal ones; `[target.*]` variants are merged
/// into each.
const OWNERSHIP_DEPENDENCY_TABLES: [&str; 3] =
    ["dependencies", "build-dependencies", "dev-dependencies"];

/// Catch ownership drift the activation walk cannot see: that walk only
/// follows crates a package's *generated feature entries* reach, so a crate
/// that links another package's crate unconditionally is invisible to it.
/// This report reads every workspace member's dependency tables directly and
/// checks each non-optional first-party edge against the member's reach (see
/// [`crate_ownership_reach`]), so a broken package only breaks the crates
/// that need it.
pub(super) fn crate_ownership_dependency_closure_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let owners = crate_ownership_map();
    let mut mismatches = Vec::new();
    for &crate_name in owners.keys() {
        if !root
            .join("crates")
            .join(crate_name)
            .join("Cargo.toml")
            .exists()
        {
            mismatches.push(format!(
                "owned crate {crate_name} has no crates/{crate_name}/Cargo.toml"
            ));
        }
    }
    for manifest_path in workspace_member_manifests(root)? {
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|err| format!("read {}: {err}", manifest_path.display()))?;
        let manifest_value = toml::from_str::<toml::Value>(&text)
            .map_err(|err| format!("parse {}: {err}", manifest_path.display()))?;
        let Some(crate_name) = manifest_value
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
        else {
            return Err(format!("{} has no package name", manifest_path.display()));
        };
        for table in OWNERSHIP_DEPENDENCY_TABLES {
            let dependencies = read_cargo_dependency_table(&manifest_path, &manifest_value, table)?;
            mismatches.extend(crate_ownership_mismatches(
                crate_name,
                table,
                &dependencies,
                &owners,
            ));
        }
    }

    Ok(EnginePackageContextReport {
        name: "crate-ownership-closure",
        manifest: root.join("crates"),
        mismatches,
    })
}

/// The manifests of the root `Cargo.toml`'s `[workspace] members`.
fn workspace_member_manifests(root: &Path) -> Result<Vec<PathBuf>, String> {
    let path = root.join("Cargo.toml");
    let text =
        std::fs::read_to_string(&path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = toml::from_str::<toml::Value>(&text)
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("members"))
        .and_then(toml::Value::as_array)
        .ok_or_else(|| format!("{} has no [workspace] members", path.display()))?
        .iter()
        .map(|member| {
            member
                .as_str()
                .map(|member| root.join(member).join("Cargo.toml"))
                .ok_or_else(|| format!("{} has a non-string workspace member", path.display()))
        })
        .collect()
}

/// Maps every catalog-owned crate to the package id(s) that list it in
/// their `crates` field. A crate absent from this map belongs to no package:
/// a dependency on one carries no package, and its own edges are held to the
/// required packages (see [`crate_ownership_reach`]). Crates present
/// under more than one package are exactly the `ALLOWED_SHARED_CRATES`
/// entries; `validate_raw_catalog` already rejects any other collision at
/// parse time, so this map does not need to re-check that invariant.
pub(super) fn crate_ownership_map() -> BTreeMap<&'static str, Vec<&'static str>> {
    let mut owners = BTreeMap::<&'static str, Vec<&'static str>>::new();
    for spec in catalog() {
        for owned in spec.crates {
            owners.entry(owned).or_default().push(spec.id);
        }
    }
    owners
}

/// Widen `reach` for an editor crate. An editor crate links only into the
/// editor app, which exists only with the editor package, so that package and
/// its requirements are always there beside it: what they own is within its
/// reach. Another package's crates stay out of reach; an editor crate takes
/// those through a feature that package forwards to it, the way
/// `acacia-graph-editor?/animation3d` does.
fn extend_reach_of_editor_crate(crate_name: &str, reach: &mut BTreeSet<&'static str>) {
    if catalog()
        .iter()
        .any(|spec| spec.editor_crates.contains(&crate_name))
    {
        reach.insert(EDITOR_CORE_PACKAGE);
        reach.extend(package_dependency_closure(EDITOR_CORE_PACKAGE));
    }
}

/// True if `dependency` is legal for an activator whose reachable closure is
/// `allowed`: either `dependency` already names something in the closure
/// (a package id, including the activator itself when the caller inserts
/// it), or `dependency` names a crate the catalog assigns to one or more
/// owning packages and at least one of those owners is in the closure. The
/// second case is the any-of-owners rule for `ALLOWED_SHARED_CRATES`
/// crates — the same rule `crate_ownership_mismatches` applies to
/// first-party dependency edges below, extended here to the
/// feature-activation walk.
pub(super) fn engine_dependency_reachable(
    dependency: &str,
    allowed: &BTreeSet<&'static str>,
    owners: &BTreeMap<&'static str, Vec<&'static str>>,
) -> bool {
    allowed.contains(dependency)
        || owners
            .get(dependency)
            .is_some_and(|target_owners| target_owners.iter().any(|owner| allowed.contains(owner)))
}

/// The packages a crate may link unconditionally: every package that owns it
/// with their `requires` closures, the editor package's reach for an editor
/// crate (see [`extend_reach_of_editor_crate`]). A crate no package owns,
/// tool hosts included, is built whatever the selection, so it reaches only
/// the required packages every build has; it takes an optional package
/// through an optional dependency.
fn crate_ownership_reach(
    crate_name: &str,
    owners: &BTreeMap<&'static str, Vec<&'static str>>,
) -> BTreeSet<&'static str> {
    let mut reach = BTreeSet::new();
    let base = match owners.get(crate_name) {
        Some(owning_packages) => owning_packages.clone(),
        None => catalog()
            .iter()
            .filter(|spec| spec.kind == EnginePackageKind::Required)
            .map(|spec| spec.id)
            .collect(),
    };
    for package in base {
        reach.insert(package);
        reach.extend(package_dependency_closure(package));
    }
    extend_reach_of_editor_crate(crate_name, &mut reach);
    reach
}

/// A non-optional first-party dependency edge, in any table, is legal iff
/// some package that owns the target crate is within the source crate's
/// reach ([`crate_ownership_reach`]). Optional dependencies are the
/// sanctioned weak-edge pattern this catalog uses throughout (an
/// `acacia-X?/feat` forward activates them only when another package
/// selection has already turned the crate on, e.g. commits
/// `29d77a1a`/`ad4b3167`/`a5048276`); that activation path is policed
/// separately by the engine-dependency-model contract's feature-activation
/// walk (`validate_activated_crate_dependencies_match_catalog`, which
/// resolves a forwarded crate through `crate_ownership_map` when the
/// forward target is not itself a package id), so weak edges are exempt
/// here.
pub(super) fn crate_ownership_mismatches(
    crate_name: &str,
    table: &str,
    dependencies: &BTreeMap<String, CargoDependencyInfo>,
    owners: &BTreeMap<&'static str, Vec<&'static str>>,
) -> Vec<String> {
    let reach = crate_ownership_reach(crate_name, owners);
    let mut mismatches = Vec::new();
    for (dependency, info) in dependencies {
        if info.optional || dependency.as_str() == crate_name {
            continue;
        }
        let Some(target_owners) = owners.get(dependency.as_str()) else {
            continue;
        };
        if target_owners.iter().any(|owner| reach.contains(owner)) {
            continue;
        }
        let source = match owners.get(crate_name) {
            Some(owning_packages) => format!(
                "{crate_name} (owned by {}) reaches only its packages and their requirements",
                owning_packages.join(", ")
            ),
            None => format!(
                "{crate_name} belongs to no package, so it reaches only the required packages"
            ),
        };
        mismatches.push(format!(
            "{crate_name} [{table}] links {dependency} (owned by {}) unconditionally, but {source}: take {dependency} through an optional dependency behind a package feature, or move the code that needs it into a crate whose package reaches it",
            target_owners.join(", "),
        ));
    }
    mismatches
}

mod edge_feature_purity;
mod profiles;
mod server_headless;

pub(super) use edge_feature_purity::edge_feature_purity_contract_report;
pub(super) use profiles::{editor_build_profile_contract_report, managed_define_contract_report};
pub(super) use server_headless::managed_server_headlessness_contract_report;

#[cfg(test)]
pub(super) use edge_feature_purity::{
    GraphEdge, GraphNode, edge_feature_purity_mismatches, first_party_edges, is_tooling_feature,
};
