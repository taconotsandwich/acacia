use cargo_metadata::Package;

use super::dimension_hubs::DIMENSION_HUBS;
use super::dimension_taxonomy::{
    Dimension, Guard, default_dimensions, dimension_activations, dimension_commitments,
    gate_dimension,
};
use super::workspace_graph::workspace_packages;
use super::*;

#[test]
fn dimension_gates_forward_only_their_own_dimension() {
    let metadata = metadata();
    let commitments = dimension_commitments(metadata);
    let mut offenders = Vec::new();
    for package in workspace_packages(metadata) {
        let name = package.name.as_ref();
        for activation in dimension_activations(package) {
            let Guard::Feature(feature) = &activation.guard else {
                continue;
            };
            let Some(gate) = gate_dimension(feature) else {
                continue;
            };
            if gate != activation.dimension {
                offenders.push(format!(
                    "{name} -> {} -> {} (enabled by feature `{feature}`)",
                    activation.dependency,
                    activation.dimension.gate()
                ));
            }
        }
        for dimension in Dimension::ALL {
            let Some(entries) = package.features.get(dimension.gate()) else {
                continue;
            };
            for entry in entries {
                let Some(optional) = entry.strip_prefix("dep:") else {
                    continue;
                };
                if commitments.get(optional) == Some(&BTreeSet::from([dimension.other()])) {
                    offenders.push(format!(
                        "{name} -> {optional} -> dep: entry of feature `{}` links a crate \
                         committed to {}",
                        dimension.gate(),
                        dimension.other().gate()
                    ));
                }
            }
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "a dimension gate must forward only its own dimension, found: {}",
        offenders.join("; ")
    );
}

#[test]
fn only_designated_hubs_enable_both_dimensions() {
    let metadata = metadata();
    let hubs: BTreeSet<&str> = DIMENSION_HUBS.iter().map(|(hub, _)| *hub).collect();
    let mut offenders = Vec::new();
    let mut exercised: BTreeSet<&str> = BTreeSet::new();
    for package in workspace_packages(metadata) {
        let name = package.name.as_ref();
        let mut unguarded: BTreeMap<String, BTreeMap<Dimension, Vec<Guard>>> = BTreeMap::new();
        for activation in dimension_activations(package) {
            if activation.guard.guards(activation.dimension) {
                continue;
            }
            unguarded
                .entry(activation.dependency)
                .or_default()
                .entry(activation.dimension)
                .or_default()
                .push(activation.guard);
        }
        for (dependency, dimensions) in unguarded {
            if dimensions.len() < 2 {
                continue;
            }
            if hubs.contains(name) {
                exercised.insert(name);
                continue;
            }
            let detail = dimensions
                .iter()
                .map(|(dimension, guards)| {
                    let guards: Vec<String> = guards.iter().map(Guard::describe).collect();
                    format!("{} via {}", dimension.gate(), guards.join(" + "))
                })
                .collect::<Vec<_>>()
                .join(", ");
            offenders.push(format!("{name} -> {dependency} -> {detail}"));
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "only a designated dimension hub may enable both dimensions of one dependency outside \
         its own gate, found: {}",
        offenders.join("; ")
    );
    for (hub, rationale) in DIMENSION_HUBS {
        assert!(
            exercised.contains(hub),
            "{hub} no longer enables both dimensions of any dependency -- drop it from \
             DIMENSION_HUBS instead of leaving the exemption (\"{rationale}\") standing"
        );
    }
}

#[test]
fn navigation_core_crate_does_not_select_a_world_dimension() {
    let metadata = metadata();
    let packages: BTreeMap<&str, &Package> = workspace_packages(metadata)
        .into_iter()
        .map(|package| (package.name.as_ref(), package))
        .collect();
    let navigation = packages["acacia-navigation-core"];
    assert!(
        dimension_activations(navigation).is_empty(),
        "acacia-navigation-core must leave dimension selection to its 2D/3D runtime gates"
    );

    let leaked_defaults = navigation
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind != DependencyKind::Development)
        .filter(|dependency| dependency.uses_default_features)
        .filter_map(|dependency| packages.get(dependency.name.as_str()))
        .flat_map(|dependency| default_dimensions(dependency))
        .collect::<BTreeSet<_>>();
    assert!(
        leaked_defaults.is_empty(),
        "acacia-navigation-core dependencies enabled dimensions by default: {leaked_defaults:?}"
    );
}

#[test]
fn dimension_owned_crates_exclude_the_other_dimension() {
    let metadata = metadata();
    let commitments = dimension_commitments(metadata);
    let packages: BTreeMap<&str, &Package> = workspace_packages(metadata)
        .into_iter()
        .map(|package| (package.name.as_ref(), package))
        .collect();
    let mut offenders = Vec::new();
    for package in workspace_packages(metadata) {
        let name = package.name.as_ref();
        let owned = match commitments.get(name) {
            Some(dimensions) if dimensions.len() == 1 => {
                *dimensions.iter().next().expect("length checked above")
            }
            _ => continue,
        };
        let other = BTreeSet::from([owned.other()]);
        for dependency in &package.dependencies {
            if dependency.kind == DependencyKind::Development {
                continue;
            }
            let Some(target) = packages.get(dependency.name.as_str()) else {
                continue;
            };
            if commitments.get(dependency.name.as_str()) == Some(&other) {
                offenders.push(format!(
                    "{name} ({}) -> {} -> that crate is committed to {}",
                    owned.gate(),
                    dependency.name,
                    owned.other().gate()
                ));
                continue;
            }
            if dependency.uses_default_features
                && default_dimensions(target).contains(&owned.other())
            {
                offenders.push(format!(
                    "{name} ({}) -> {} -> its default features enable {}, narrow the \
                     dependency with default-features = false",
                    owned.gate(),
                    dependency.name,
                    owned.other().gate()
                ));
            }
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "a dimension-owned crate must not pull the other dimension into its graph, found: {}",
        offenders.join("; ")
    );
}
