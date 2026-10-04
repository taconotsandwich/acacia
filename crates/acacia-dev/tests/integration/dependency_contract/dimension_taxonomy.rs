use std::collections::{BTreeMap, BTreeSet};

use cargo_metadata::{DependencyKind, Metadata, Package};

use super::workspace_graph::workspace_packages;

// ---------------------------------------------------------------------------
// Dimension taxonomy.
//
// The workspace compiles two world dimensions behind one canonical gate pair,
// `dimension-2d` and `dimension-3d`. Everything below is a property of the real
// dependency and feature tables, never of a feature name: `lighting-2d`
// (acacia-render2d), `physics-2d`/`physics-3d` (acacia-tilemap, acacia-terrain,
// acacia-vfx), `particles2d`/`particles3d` (acacia-vfx) and `post3d`
// (acacia-post) all carry a dimension in their name while gating an optional
// dependency or a rendering domain rather than a world dimension, so a
// name-shaped check would report all four as cross-dimension edges.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Dimension {
    Two,
    Three,
}

impl Dimension {
    pub(crate) const ALL: [Dimension; 2] = [Dimension::Two, Dimension::Three];

    pub(crate) fn gate(self) -> &'static str {
        match self {
            Dimension::Two => "dimension-2d",
            Dimension::Three => "dimension-3d",
        }
    }

    pub(crate) fn other(self) -> Self {
        match self {
            Dimension::Two => Dimension::Three,
            Dimension::Three => Dimension::Two,
        }
    }
}

// Exact match against the canonical pair. H8 collapsed the one surviving
// variant (`internal-core2d`/`internal-core3d`) onto these names, so an exact
// match is both sufficient and the only test that cannot pick up a lookalike.
pub(crate) fn gate_dimension(feature: &str) -> Option<Dimension> {
    Dimension::ALL
        .into_iter()
        .find(|dimension| dimension.gate() == feature)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Guard {
    // Selected unconditionally by a dependency declaration.
    DependencyTable,
    // Selected by a feature of the depending crate.
    Feature(String),
}

impl Guard {
    // An activation is gate-guarded when a crate performs it from inside its
    // own gate of the same dimension. That shape is dimension-preserving by
    // construction: enabling `dimension-2d` on the crate can never enable
    // `dimension-3d` on the dependency. It is how the aggregation layer
    // (acacia-runtime, acacia-scripting-ffi, acacia-script-cs) fans the gate
    // out over ten dependencies at once without ever joining the two.
    pub(crate) fn guards(&self, dimension: Dimension) -> bool {
        matches!(self, Guard::Feature(feature) if feature == dimension.gate())
    }

    pub(crate) fn describe(&self) -> String {
        match self {
            Guard::DependencyTable => "dependency table".to_string(),
            Guard::Feature(feature) => format!("feature `{feature}`"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Activation {
    pub(crate) dependency: String,
    pub(crate) dimension: Dimension,
    pub(crate) guard: Guard,
}

// Every dimension gate `package` turns on for one of its non-development
// dependencies, from both places a manifest can do it: the `features` list of
// a dependency declaration, and a `dep/dimension-Nd` (or `dep?/dimension-Nd`)
// entry of one of the crate's own features. Development edges are excluded for
// the same reason `non_dev_closure` excludes them -- a test-only dependency
// puts nothing into anyone's shipped graph. The result is sorted, so failure
// messages do not depend on manifest or filesystem order.
pub(crate) fn dimension_activations(package: &Package) -> Vec<Activation> {
    let shipped: BTreeSet<&str> = package
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind != DependencyKind::Development)
        .map(|dependency| dependency.name.as_str())
        .collect();
    let mut activations = Vec::new();
    for dependency in &package.dependencies {
        if dependency.kind == DependencyKind::Development {
            continue;
        }
        for feature in &dependency.features {
            if let Some(dimension) = gate_dimension(feature) {
                activations.push(Activation {
                    dependency: dependency.name.clone(),
                    dimension,
                    guard: Guard::DependencyTable,
                });
            }
        }
    }
    for (feature, entries) in &package.features {
        for entry in entries {
            let Some((dependency, selected)) = entry.split_once('/') else {
                continue;
            };
            let dependency = dependency.trim_end_matches('?');
            if !shipped.contains(dependency) {
                continue;
            }
            if let Some(dimension) = gate_dimension(selected) {
                activations.push(Activation {
                    dependency: dependency.to_string(),
                    dimension,
                    guard: Guard::Feature(feature.clone()),
                });
            }
        }
    }
    activations.sort();
    activations.dedup();
    activations
}

// The dimensions a crate commits its own build to. Exactly one means the crate
// is dimension-owned (acacia-light2d, acacia-terrain, ...); both means it
// either forwards its own gate or aggregates; none means dimension-neutral --
// acacia-vfx is the notable member, holding both particle backends behind
// `particles2d`/`particles3d` while activating no gate at all.
pub(crate) fn dimension_commitments(metadata: &Metadata) -> BTreeMap<String, BTreeSet<Dimension>> {
    let mut commitments: BTreeMap<String, BTreeSet<Dimension>> = BTreeMap::new();
    for package in workspace_packages(metadata) {
        let entry = commitments
            .entry(package.name.as_ref().to_string())
            .or_default();
        for activation in dimension_activations(package) {
            entry.insert(activation.dimension);
        }
    }
    commitments
}

// The gates a crate's default feature set reaches through its own features.
// acacia-node is the workspace's one dual-default crate, so a dependency on it
// that keeps default features on is a both-dimension edge with no gate at all.
pub(crate) fn default_dimensions(package: &Package) -> BTreeSet<Dimension> {
    let mut reached = BTreeSet::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<&str> = package
        .features
        .get("default")
        .map(|entries| entries.iter().map(String::as_str).collect())
        .unwrap_or_default();
    while let Some(entry) = queue.pop() {
        if entry.contains('/') || !seen.insert(entry) {
            continue;
        }
        if let Some(dimension) = gate_dimension(entry) {
            reached.insert(dimension);
        }
        if let Some(nested) = package.features.get(entry) {
            queue.extend(nested.iter().map(String::as_str));
        }
    }
    reached
}
