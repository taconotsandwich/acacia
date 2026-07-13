use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use crate::{
    catalog, catalog_hash, editor_build_profile_root, editor_cargo_features_for_packages,
    generated_cargo_features_for_context, list_editor_build_profiles,
    managed_engine_package_define, managed_engine_package_defines, package_spec,
    CargoFeatureContext, EnginePackageSpec,
};

use super::cargo_manifest::{
    read_cargo_dependencies, read_cargo_manifest_info, read_cargo_manifest_info_optional_features,
    read_target_feature_names, CargoDependencyInfo, CargoManifestInfo,
};
use super::{
    resolve_editor_build_plan, EnginePackageContextReport, ENGINE_PACKAGE_FEATURE_CONTEXTS,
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

fn validate_generated_feature_entry(
    source_manifest: &Path,
    manifest: &CargoManifestInfo,
    feature: &str,
    entry: &str,
    target_feature_cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    if let Some(dep) = entry.strip_prefix("dep:") {
        match manifest.dependencies.get(dep) {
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
                if dep == "acacia-editor" && !weak && feature != "editor-package-acacia-editor" {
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
            for feature in package_features_for_context(spec, context.context) {
                let Some(entries) = generated.get(*feature) else {
                    continue;
                };
                for required in spec.requires {
                    let Some(required_spec) = package_spec(required) else {
                        continue;
                    };
                    for required_feature in
                        package_features_for_context(required_spec, context.context)
                    {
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

/// How a generated feature entry activates a non-package crate.
///
/// A `dep:` entry activates the whole crate, so its unconditional
/// dependencies are attributed to the activating package — plus the default
/// feature closure, unless the consumer declares the dependency with
/// `default-features = false`. A `crate/feature` forward attributes only the
/// forwarded feature's activations; consumer crates named in forwards (for
/// example `acacia-scripting/acacia-physics2d`) carry large unconditional
/// dependency sets that are compiled regardless of package selection, so
/// attributing those to the forwarding package would only produce noise.
pub(super) enum CrateActivation<'a> {
    Full { default_features: bool },
    Feature(&'a str),
}

/// Catch package-graph/compile-graph drift hidden in crates the catalog
/// activates without owning: a `dep:` entry can pull in a crate whose own
/// Cargo.toml links further engine packages (the way `acacia-tilemap`,
/// activated by the `acacia-render2d` package, once unconditionally linked
/// `acacia-physics2d`). Every engine dependency such a crate activates must
/// sit inside the activating package's requires closure.
fn validate_activated_crate_dependencies_match_catalog(
    root: &Path,
    package_ids: &BTreeSet<&'static str>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    let mut findings = BTreeSet::<String>::new();
    let owners = crate_ownership_map();
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let consumer = read_cargo_manifest_info(&root.join(context.manifest))?;
        let generated = generated_cargo_features_for_context(context.context)
            .into_iter()
            .map(|feature| (feature.name.to_string(), feature.entries.clone()))
            .collect::<BTreeMap<_, _>>();
        for spec in catalog() {
            let mut allowed = package_dependency_closure(spec.id);
            allowed.insert(spec.id);
            for feature in package_features_for_context(spec, context.context) {
                let Some(entries) = generated.get(*feature) else {
                    continue;
                };
                for entry in entries {
                    let (crate_name, forwarded_feature) =
                        if let Some(dep) = entry.strip_prefix("dep:") {
                            (dep, None)
                        } else if let Some((dep, dep_feature)) = entry.split_once('/') {
                            (dep.strip_suffix('?').unwrap_or(dep), Some(dep_feature))
                        } else {
                            continue;
                        };
                    if package_ids.contains(crate_name) {
                        // Primary crates are validated against their own
                        // package by validate_source_crate_dependencies_match_catalog.
                        continue;
                    }
                    let Some(dependency_info) = consumer.dependencies.get(crate_name) else {
                        continue;
                    };
                    let Some(target_manifest) = dependency_info.path.as_ref() else {
                        continue;
                    };
                    let activation = match forwarded_feature {
                        Some(feature) => CrateActivation::Feature(feature),
                        None => CrateActivation::Full {
                            default_features: dependency_info.default_features,
                        },
                    };
                    let manifest = read_cargo_manifest_info_optional_features(target_manifest)?;
                    for dependency in
                        activated_engine_dependencies(&manifest, package_ids, activation)
                    {
                        if engine_dependency_reachable(&dependency, &allowed, &owners) {
                            continue;
                        }
                        if let Some(target_owners) = owners.get(dependency.as_str()) {
                            findings.insert(format!(
                                "activated crate {crate_name} (enabled by engine package {} entry {entry}) depends on shared crate {dependency} (owned by {}), but no package reachable from {} owns {dependency}",
                                spec.id,
                                target_owners.join(", "),
                                spec.id
                            ));
                        } else {
                            findings.insert(format!(
                                "activated crate {crate_name} (enabled by engine package {} entry {entry}) depends on engine package {dependency}, but {dependency} is not in the catalog requires closure for {}",
                                spec.id, spec.id
                            ));
                        }
                    }
                }
            }
        }
    }
    mismatches.extend(findings);
    Ok(())
}

pub(super) fn activated_engine_dependencies(
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    activation: CrateActivation<'_>,
) -> BTreeSet<String> {
    let mut activated = BTreeSet::new();
    match activation {
        CrateActivation::Full { default_features } => {
            let owners = crate_ownership_map();
            for (dependency, info) in &manifest.dependencies {
                if info.optional {
                    continue;
                }
                if package_ids.contains(dependency.as_str())
                    || owners.contains_key(dependency.as_str())
                {
                    activated.insert(dependency.clone());
                }
            }
            if default_features {
                collect_default_activated_engine_dependencies(
                    manifest,
                    package_ids,
                    &mut activated,
                );
            }
        }
        CrateActivation::Feature(feature) => {
            let mut seen = BTreeSet::new();
            collect_feature_activated_engine_dependencies(
                feature,
                manifest,
                package_ids,
                &mut seen,
                &mut activated,
            );
        }
    }
    activated
}

fn collect_default_activated_engine_dependencies(
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    output: &mut BTreeSet<String>,
) {
    let mut seen = BTreeSet::new();
    collect_feature_activated_engine_dependencies(
        "default",
        manifest,
        package_ids,
        &mut seen,
        output,
    );
}

fn collect_feature_activated_engine_dependencies(
    feature: &str,
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    seen: &mut BTreeSet<String>,
    output: &mut BTreeSet<String>,
) {
    if !seen.insert(feature.to_string()) {
        return;
    }
    let Some(entries) = manifest.features.get(feature) else {
        return;
    };
    let owners = crate_ownership_map();
    for entry in entries {
        if let Some(dependency) = entry.strip_prefix("dep:") {
            if package_ids.contains(dependency) || owners.contains_key(dependency) {
                output.insert(dependency.to_string());
            }
            continue;
        }
        if let Some((dependency, _)) = entry.split_once('/') {
            // Weak forwards (`crate?/feature`) activate nothing by
            // themselves — they fire only when another selection has already
            // enabled the crate, and that selection carries the attribution.
            if dependency.ends_with('?') {
                continue;
            }
            if package_ids.contains(dependency) || owners.contains_key(dependency) {
                output.insert(dependency.to_string());
            }
            continue;
        }
        collect_feature_activated_engine_dependencies(entry, manifest, package_ids, seen, output);
    }
}

pub(super) fn package_dependency_closure(package_id: &str) -> BTreeSet<&'static str> {
    let mut visited = BTreeSet::new();
    let mut stack = package_spec(package_id)
        .map(|spec| spec.requires.to_vec())
        .unwrap_or_default();
    while let Some(required) = stack.pop() {
        if !visited.insert(required) {
            continue;
        }
        if let Some(spec) = package_spec(required) {
            stack.extend(spec.requires.iter().copied());
        }
    }
    visited
}

/// Catch ownership drift the activation walk cannot see: that walk only
/// follows crates a package's *generated feature entries* reach, so a crate
/// the catalog owns outright (via `crates = [...]`) but never activates
/// through a `dep:`/`crate?/feature` entry — because it is unconditionally
/// linked instead — is invisible to it. This report closes that gap by
/// reading every owned crate's real `[dependencies]` table directly and
/// checking each first-party edge against its owner's requires closure.
pub(super) fn crate_ownership_dependency_closure_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let owners = crate_ownership_map();
    let mut mismatches = Vec::new();
    for (&crate_name, owning_packages) in &owners {
        let manifest_path = root.join("crates").join(crate_name).join("Cargo.toml");
        if !manifest_path.exists() {
            mismatches.push(format!(
                "owned crate {crate_name} has no crates/{crate_name}/Cargo.toml"
            ));
            continue;
        }
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|err| format!("read {}: {err}", manifest_path.display()))?;
        let manifest_value = text
            .parse::<toml::Value>()
            .map_err(|err| format!("parse {}: {err}", manifest_path.display()))?;
        let dependencies = read_cargo_dependencies(&manifest_path, &manifest_value)?;
        mismatches.extend(crate_ownership_mismatches(
            crate_name,
            owning_packages,
            &dependencies,
            &owners,
        ));
    }

    Ok(EnginePackageContextReport {
        name: "crate-ownership-closure",
        manifest: root.join("crates"),
        mismatches,
    })
}

/// Maps every catalog-owned crate to the package id(s) that list it in
/// their `crates` field. A crate absent from this map is unowned infra: it
/// carries no catalog feature-forwarding surface, so a dependency on one is
/// always legal — there is nothing to police it against. Crates present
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

/// A non-optional first-party dependency edge is legal iff some package
/// that owns the source crate also reaches (via `requires`, or by being) a
/// package that owns the target crate. Optional dependencies are the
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
    owning_packages: &[&'static str],
    dependencies: &BTreeMap<String, CargoDependencyInfo>,
    owners: &BTreeMap<&'static str, Vec<&'static str>>,
) -> Vec<String> {
    let mut mismatches = Vec::new();
    for (dependency, info) in dependencies {
        if info.optional || dependency.as_str() == crate_name {
            continue;
        }
        let Some(target_owners) = owners.get(dependency.as_str()) else {
            continue;
        };
        let legal = owning_packages.iter().any(|&owner_source| {
            let mut closure = package_dependency_closure(owner_source);
            closure.insert(owner_source);
            target_owners
                .iter()
                .any(|owner_target| closure.contains(owner_target))
        });
        if !legal {
            mismatches.push(format!(
                "owned crate {crate_name} (owned by {}) depends on {dependency} (owned by {}), but no package that owns {crate_name} reaches a package that owns {dependency} in the catalog requires graph",
                owning_packages.join(", "),
                target_owners.join(", "),
            ));
        }
    }
    mismatches
}

pub(super) fn package_features_for_context(
    spec: &EnginePackageSpec,
    context: CargoFeatureContext,
) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Runtime => spec.runtime_features,
        CargoFeatureContext::Import => spec.import_features,
        CargoFeatureContext::Scripting => spec.scripting_features,
        CargoFeatureContext::ScriptingFfi => spec.scripting_ffi_features,
        CargoFeatureContext::Editor => spec.editor_features,
        CargoFeatureContext::EditorManifest => spec.editor_manifest_features,
        CargoFeatureContext::EditorRuntime => spec.editor_runtime_features,
        CargoFeatureContext::EditorShell => spec.editor_shell_features,
    }
}

pub(super) fn editor_build_profile_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let profile_root = editor_build_profile_root(root);
    let mut mismatches = Vec::new();
    let profiles = list_editor_build_profiles(&profile_root).map_err(|err| err.to_string())?;
    for profile in profiles {
        let plan = resolve_editor_build_plan(&profile_root, &profile.id)?;
        let expected_features = editor_cargo_features_for_packages(&plan.packages);
        let shell_features = generated_cargo_features_for_context(CargoFeatureContext::EditorShell)
            .into_iter()
            .map(|feature| feature.name)
            .collect::<BTreeSet<_>>();
        for feature in &expected_features {
            if !shell_features.contains(feature) {
                mismatches.push(format!(
                    "profile {} selects undeclared editor-shell feature {feature}",
                    profile.id
                ));
            }
        }
        if plan.manifest.enabled.as_slice() != plan.packages.enabled() {
            mismatches.push(format!(
                "profile {} manifest enabled package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.requested.as_slice() != plan.packages.requested() {
            mismatches.push(format!(
                "profile {} manifest requested package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "profile {} manifest managed defines do not match enabled packages",
                profile.id
            ));
        }
        if plan.manifest.catalog_hash != catalog_hash() {
            mismatches.push(format!(
                "profile {} manifest catalog hash does not match current catalog",
                profile.id
            ));
        }
    }

    for selection in [
        "acacia-ui",
        "acacia-render2d,acacia-ui",
        "acacia-render3d,acacia-animation",
        "acacia-import-gltf",
        "acacia-import-fbx,acacia-animation",
        "acacia-import-obj",
        "acacia-video",
    ] {
        let plan = resolve_editor_build_plan(&profile_root, selection)?;
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "custom selection {selection} managed defines do not match enabled packages"
            ));
        }
    }

    Ok(EnginePackageContextReport {
        name: "editor-build-profiles",
        manifest: profile_root,
        mismatches,
    })
}

pub(super) fn managed_define_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let full = resolve_editor_build_plan(&editor_build_profile_root(root), "full")?;
    let defines = full
        .manifest
        .managed_defines
        .split(';')
        .collect::<BTreeSet<_>>();
    if !defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED") {
        mismatches.push("managed defines must include ACACIA_ENGINE_PACKAGE_FILTERED".to_string());
    }
    for package in full.packages.enabled() {
        let define = managed_engine_package_define(package);
        if !defines.contains(define.as_str()) {
            mismatches.push(format!("full profile is missing managed define {define}"));
        }
    }

    for path in [
        "crates/acacia-dev/src/engine_packages.rs",
        "crates/acacia-launcher/src/lib.rs",
        "crates/acacia-editor-shell/src/app/startup_packages.rs",
        "dotnet/Acacia/Engine/Acacia.Engine.csproj",
        "dotnet/Acacia/Editor/Acacia.Editor.csproj",
    ] {
        let full_path = root.join(path);
        let text = std::fs::read_to_string(&full_path)
            .map_err(|err| format!("read {}: {err}", full_path.display()))?;
        if !text.contains("AcaciaEnginePackageDefines")
            && !text.contains("managed_defines")
            && !text.contains("managedDefines")
            && !text.contains("EditorPackageBuildManifest")
        {
            mismatches.push(format!(
                "{path} is not wired to editor package managed defines"
            ));
        }
    }

    Ok(EnginePackageContextReport {
        name: "managed-defines",
        manifest: root.join("crates/acacia-dev/src/engine_packages.rs"),
        mismatches,
    })
}
