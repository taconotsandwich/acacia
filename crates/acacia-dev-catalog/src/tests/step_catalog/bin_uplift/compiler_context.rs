use std::collections::{BTreeMap, BTreeSet};

use super::Program;
use crate::cargo_inventory::FeaturePredicate;

/// Only facts established by the current Cargo compiler root. Missing facts
/// never mean disabled, and another package's feature namespace is independent.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in super::super) struct Features {
    pub(in super::super) package: String,
    pub(in super::super) values: BTreeMap<String, bool>,
    /// Whether the values also decide `cfg(feature)` gates. A build script
    /// may print more `feature` cfgs, but only Cargo's features activate an
    /// optional dependency, so the values decide the links either way.
    pub(in super::super) gates: bool,
}

#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(in super::super) struct Compiler {
    pub(in super::super) test: bool,
    pub(in super::super) features: Option<Features>,
}

impl Program {
    /// Like dispatch words, retain only facts that can select source in this
    /// package. Unknown feature names keep their conservative source union.
    pub(in super::super) fn features(
        &self,
        package: &str,
        enabled: &BTreeSet<String>,
        available: &BTreeSet<String>,
        absence_proven: bool,
        gates: bool,
    ) -> Option<Features> {
        let mut relevant = BTreeSet::new();
        for compiled in self.crates.iter().filter(|compiled| compiled.package == package) {
            for item in &compiled.unit.items {
                item.names.feature_names(&mut relevant);
            }
        }
        for ((owner, _), activators) in &self.optional_dependencies {
            if owner == package {
                relevant.extend(activators.iter().cloned());
            }
        }
        let values = relevant
            .intersection(available)
            .filter(|name| absence_proven || enabled.contains(*name))
            .map(|name| (name.clone(), enabled.contains(name)))
            .collect::<BTreeMap<_, _>>();
        (!values.is_empty()).then(|| Features {
            package: package.to_owned(),
            values,
            gates,
        })
    }

    /// Restrict only root-package optional edges whose every activation is
    /// proven disabled. Another alias or transitive path still retains a crate.
    pub(in super::super) fn compiler_links(&self, root: usize, features: Option<&Features>) -> BTreeSet<usize> {
        let Some(features) = features else {
            return self.links(root).clone();
        };
        let admitted = |owner: usize, alias: &str| {
            let package = &self.crates[owner].package;
            package != &features.package
                || !self
                    .optional_dependencies
                    .get(&(package.clone(), alias.to_owned()))
                    .is_some_and(|activators| {
                        !activators.is_empty()
                            && activators
                                .iter()
                                .all(|feature| features.values.get(feature) == Some(&false))
                    })
        };
        let mut links = BTreeSet::from([root]);
        let mut queue = self.crates[root]
            .deps
            .iter()
            .filter(|(alias, _)| admitted(root, alias))
            .map(|(_, &other)| other)
            .collect::<Vec<_>>();
        while let Some(other) = queue.pop() {
            if links.insert(other) {
                queue.extend(
                    self.crates[other]
                        .deps
                        .iter()
                        .filter(|(alias, target)| self.crates[other].normal.contains(*target) && admitted(other, alias))
                        .map(|(_, &target)| target),
                );
            }
        }
        links
    }

    pub(in super::super) fn feature_values<'a>(
        &self,
        id: super::Id,
        facts: Option<&'a Features>,
    ) -> Option<&'a BTreeMap<String, bool>> {
        facts
            .filter(|facts| facts.gates && facts.package == self.crates[id.0].package)
            .map(|facts| &facts.values)
    }
}

pub(in super::super) fn admitted(gate: &FeaturePredicate, values: &BTreeMap<String, bool>) -> Option<bool> {
    let referenced = gate.referenced_features();
    if !referenced.iter().all(|name| values.contains_key(name)) {
        return None;
    }
    let enabled = values
        .iter()
        .filter(|(_, enabled)| **enabled)
        .map(|(name, _)| name.clone())
        .collect();
    Some(gate.matches(&enabled))
}
