use super::*;

/// How a generated feature entry activates a non-package crate.
///
/// A `dep:` entry activates the whole crate, so its unconditional
/// dependencies and the features it enables on them are attributed to the
/// activating package — plus the default feature closure, unless the
/// consumer declares the dependency with `default-features = false`. A
/// `crate/feature` forward attributes only the forwarded feature's
/// activations; consumer crates named in forwards (for
/// example `acacia-script-cs/acacia-physics2d`) carry large unconditional
/// dependency sets that are compiled regardless of package selection, so
/// attributing those to the forwarding package would only produce noise.
pub(in crate::feature_sync) enum CrateActivation<'a> {
    Full { default_features: bool },
    Feature(&'a str),
}

/// Catch package-graph/compile-graph drift hidden in crates the catalog
/// activates without owning: a `dep:` entry can pull in a crate whose own
/// Cargo.toml links further engine packages (the way `acacia-tilemap`,
/// activated by the `acacia-rendering2d` package, once unconditionally linked
/// `acacia-physics2d`). Every engine dependency such a crate activates must
/// sit inside the activating package's requires closure.
pub(in crate::feature_sync) fn activated_crate_target<'a>(
    entry: &'a str,
    package_ids: &BTreeSet<&str>,
) -> Option<(&'a str, Option<&'a str>, bool)> {
    let (crate_name, forwarded_feature, weak) = if let Some(dep) = entry.strip_prefix("dep:") {
        (dep, None, false)
    } else if let Some((dep, dep_feature)) = entry.split_once('/') {
        let (dep, weak) = dep
            .strip_suffix('?')
            .map_or((dep, false), |dep| (dep, true));
        (dep, Some(dep_feature), weak)
    } else {
        return None;
    };

    // A bare activation of a package's primary crate duplicates the source
    // crate's default-edge validation. A forwarded feature does not: another
    // package selected that feature, so it must be checked against that
    // activating package's closure even when crate and package ids coincide.
    if forwarded_feature.is_none() && package_ids.contains(crate_name) {
        return None;
    }

    Some((crate_name, forwarded_feature, weak))
}

pub(super) fn validate_activated_crate_dependencies_match_catalog(
    root: &Path,
    package_ids: &BTreeSet<&'static str>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    let mut findings = BTreeSet::<String>::new();
    let owners = crate_ownership_map();
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let consumer = read_cargo_manifest_info(&root.join(context.manifest))?;
        // A feature of the consumer is only ever on where the consumer is
        // built, so the consumer's own packages are there beside the
        // activating one: the editor package wherever an editor crate's
        // feature turns another crate on.
        let consumer_reach =
            crate_ownership_reach(&target_crate_name(&root.join(context.manifest))?, &owners);
        let generated = generated_cargo_features_for_context(context.context)
            .into_iter()
            .map(|feature| (feature.name.to_string(), feature.entries.clone()))
            .collect::<BTreeMap<_, _>>();
        for spec in catalog() {
            let mut allowed = package_dependency_closure(spec.id);
            allowed.insert(spec.id);
            allowed.extend(&consumer_reach);
            for feature in features_of(context.context, spec) {
                let Some(entries) = generated.get(*feature) else {
                    continue;
                };
                for entry in entries {
                    let Some((crate_name, forwarded_feature, weak)) =
                        activated_crate_target(entry, package_ids)
                    else {
                        continue;
                    };
                    let Some(dependency_info) = consumer.dependencies.get(crate_name) else {
                        continue;
                    };
                    let weak = !forward_activates(weak, dependency_info);
                    let Some(target_manifest) = dependency_info.path.as_ref() else {
                        continue;
                    };
                    let activation = match forwarded_feature {
                        Some(feature) => CrateActivation::Feature(feature),
                        None => CrateActivation::Full {
                            default_features: dependency_info.default_features,
                        },
                    };
                    let mut entry_allowed = allowed.clone();
                    let manifest = read_cargo_manifest_info_optional_features(target_manifest)?;
                    let actual_crate = target_crate_name(target_manifest)?;
                    extend_reach_of_editor_crate(&actual_crate, &mut entry_allowed);
                    let mut baseline_features = BTreeSet::new();
                    if weak {
                        // A weak forward fires only when the target package is
                        // already active. Include that package's own closure,
                        // but still inspect the forwarded feature for edges
                        // outside both the activator and target packages.
                        if let Some(target_packages) = owners.get(actual_crate.as_str()) {
                            // A domain crate's `ffi` feature is its managed
                            // bridge, which the target package's scripting
                            // and scripting FFI entries turn on.
                            let target_contexts = if forwarded_feature == Some("ffi") {
                                &[
                                    CargoFeatureContext::ScriptingFfi,
                                    CargoFeatureContext::Scripting,
                                ][..]
                            } else {
                                std::slice::from_ref(&context.context)
                            };
                            for target_package in target_packages {
                                entry_allowed.insert(*target_package);
                                for &target_context in target_contexts {
                                    entry_allowed.extend(package_dependency_closure_for_context(
                                        target_package,
                                        target_context,
                                    ));
                                    for baseline in
                                        crate::generated_cargo_feature_entries_for_package(
                                            target_context,
                                            target_package,
                                        )
                                    {
                                        if let Some((target, Some(feature), false)) =
                                            activated_crate_target(&baseline, package_ids)
                                            && (target == crate_name || target == actual_crate)
                                            && Some(feature) != forwarded_feature
                                        {
                                            baseline_features.insert(feature.to_owned());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let mut dependencies = match forwarded_feature.filter(|_| weak) {
                        Some(feature) => incremental_feature_dependencies(
                            &manifest,
                            package_ids,
                            feature,
                            &baseline_features,
                        ),
                        None => activated_engine_dependencies(&manifest, package_ids, activation),
                    };
                    if forwarded_feature.is_none() {
                        dependencies.extend(edge_feature_dependencies(&manifest, package_ids)?);
                    }
                    for dependency in dependencies {
                        if engine_dependency_reachable(&dependency, &entry_allowed, &owners) {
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

fn target_crate_name(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let manifest = toml::from_str::<toml::Value>(&text)
        .map_err(|error| format!("parse {}: {error}", path.display()))?;
    manifest
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no package name", path.display()))
}

fn incremental_feature_dependencies(
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    feature: &str,
    baseline_features: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut baseline_entries = BTreeSet::new();
    // The forwarded feature cannot establish its own baseline, including
    // when another feature reaches it transitively.
    let mut baseline_seen = BTreeSet::from([feature.to_owned()]);
    for baseline in baseline_features {
        collect_feature_entries(
            baseline,
            manifest,
            &mut baseline_seen,
            &mut baseline_entries,
        );
    }
    let mut forwarded_entries = BTreeSet::new();
    collect_feature_entries(
        feature,
        manifest,
        &mut BTreeSet::new(),
        &mut forwarded_entries,
    );
    engine_dependencies_from_entries(
        forwarded_entries
            .difference(&baseline_entries)
            .map(String::as_str),
        package_ids,
    )
}

pub(in crate::feature_sync) fn activated_engine_dependencies(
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

/// What a crate activated whole switches on in the crates it depends on.
fn edge_feature_dependencies(
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
) -> Result<BTreeSet<String>, String> {
    let mut targets = BTreeMap::new();
    for info in manifest.dependencies.values().filter(|info| !info.optional) {
        if let Some(path) = &info.path {
            targets.insert(
                path.clone(),
                read_cargo_manifest_info_optional_features(path)?,
            );
        }
    }
    Ok(edge_feature_engine_dependencies(
        manifest,
        &targets,
        package_ids,
    ))
}

/// The engine dependencies the features on `manifest`'s unconditional edges
/// activate in `targets`, the manifests those edges name: each edge's
/// `features`, and the target's defaults unless the edge turns them off. An
/// edge that asks for another package's feature brings that package in as
/// surely as a dependency on it would, the way an editor crate asking
/// `acacia-editor` for `editor-package-acacia-timeline` builds the timeline
/// into every editor that has the crate.
fn edge_feature_engine_dependencies(
    manifest: &CargoManifestInfo,
    targets: &BTreeMap<PathBuf, CargoManifestInfo>,
    package_ids: &BTreeSet<&'static str>,
) -> BTreeSet<String> {
    let mut entries = BTreeSet::new();
    for info in manifest.dependencies.values().filter(|info| !info.optional) {
        let Some(target) = info.path.as_ref().and_then(|path| targets.get(path)) else {
            continue;
        };
        let defaults = info.default_features.then_some("default");
        let mut seen = BTreeSet::new();
        for feature in info.features.iter().map(String::as_str).chain(defaults) {
            collect_feature_entries(feature, target, &mut seen, &mut entries);
        }
    }
    engine_dependencies_from_entries(entries.iter().map(String::as_str), package_ids)
}

pub(super) fn collect_default_activated_engine_dependencies(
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
    let mut entries = BTreeSet::new();
    collect_feature_entries(feature, manifest, seen, &mut entries);
    output.extend(engine_dependencies_from_entries(
        entries.iter().map(String::as_str),
        package_ids,
    ));
}

fn collect_feature_entries(
    feature: &str,
    manifest: &CargoManifestInfo,
    seen: &mut BTreeSet<String>,
    output: &mut BTreeSet<String>,
) {
    if !seen.insert(feature.to_owned()) {
        return;
    }
    let Some(entries) = manifest.features.get(feature) else {
        return;
    };
    for entry in entries {
        if entry.starts_with("dep:") || entry.contains('/') {
            output.insert(entry.clone());
        } else {
            collect_feature_entries(entry, manifest, seen, output);
        }
    }
}

fn engine_dependencies_from_entries<'a>(
    entries: impl IntoIterator<Item = &'a str>,
    package_ids: &BTreeSet<&'static str>,
) -> BTreeSet<String> {
    let owners = crate_ownership_map();
    entries
        .into_iter()
        .filter_map(|entry| {
            let dependency = entry
                .strip_prefix("dep:")
                .or_else(|| entry.split_once('/').map(|(dependency, _)| dependency))?;
            // A weak forward does not activate the dependency by itself.
            (!dependency.ends_with('?')
                && (package_ids.contains(dependency) || owners.contains_key(dependency)))
            .then(|| dependency.to_owned())
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/feature_sync/activation/mod.rs"]
mod tests;
