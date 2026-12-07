use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::{CargoMetadata, MetadataDependency, MetadataPackage};

impl MetadataDependency {
    fn key(&self) -> &str {
        self.rename.as_deref().unwrap_or(&self.name)
    }

    fn is_normal(&self) -> bool {
        self.kind.as_deref().is_none_or(|kind| kind == "normal")
    }
}

/// What a set of requested feature values activates inside one package.
#[derive(Default)]
pub(super) struct Activation {
    features: BTreeSet<String>,
    dependencies: BTreeSet<String>,
    strong: BTreeMap<String, BTreeSet<String>>,
    weak: BTreeMap<String, BTreeSet<String>>,
}

impl Activation {
    pub(super) fn expand_node(package: &MetadataPackage, requested: &BTreeSet<String>) -> Result<Self, String> {
        Self::expand(package, requested)
    }

    pub(super) fn enables_normal_dependency(&self, package: &MetadataPackage, target_name: &str) -> bool {
        package.dependencies.iter().any(|dependency| {
            dependency.is_normal()
                && dependency.name == target_name
                && (!dependency.optional || self.dependencies.contains(dependency.key()))
        })
    }

    fn expand(package: &MetadataPackage, requested: &BTreeSet<String>) -> Result<Self, String> {
        let mut activation = Self::default();
        let mut pending = requested.iter().cloned().collect::<Vec<_>>();
        while let Some(value) = pending.pop() {
            if let Some(dependency) = value.strip_prefix("dep:") {
                activation.dependencies.insert(dependency.to_owned());
            } else if let Some((dependency, feature)) = value.split_once('/') {
                if let Some(dependency) = dependency.strip_suffix('?') {
                    activation
                        .weak
                        .entry(dependency.to_owned())
                        .or_default()
                        .insert(feature.to_owned());
                    continue;
                }
                if optional_dependency(package, dependency) {
                    activation.dependencies.insert(dependency.to_owned());
                    if package.features.contains_key(dependency) {
                        pending.push(dependency.to_owned());
                    }
                }
                activation
                    .strong
                    .entry(dependency.to_owned())
                    .or_default()
                    .insert(feature.to_owned());
            } else if !activation.features.contains(&value) {
                match package.features.get(&value) {
                    Some(values) => {
                        pending.extend(values.iter().cloned());
                        activation.features.insert(value);
                    }
                    None if value == "default" => {}
                    None if optional_dependency(package, &value) => {
                        activation.dependencies.insert(value);
                    }
                    None => {
                        return Err(format!(
                            "`{}` was requested with undefined feature `{value}`",
                            package.name
                        ));
                    }
                }
            }
        }
        Ok(activation)
    }

    /// The feature values one declared dependency receives, or `None` when
    /// the dependency is optional and not enabled.
    fn requests(&self, dependency: &MetadataDependency) -> Option<BTreeSet<String>> {
        let key = dependency.key();
        if dependency.optional && !self.dependencies.contains(key) {
            return None;
        }
        let mut requests = dependency.features.iter().cloned().collect::<BTreeSet<_>>();
        if dependency.uses_default_features {
            requests.insert("default".to_owned());
        }
        for requested in [self.strong.get(key), self.weak.get(key)].into_iter().flatten() {
            requests.extend(requested.iter().cloned());
        }
        Some(requests)
    }
}

fn optional_dependency(package: &MetadataPackage, key: &str) -> bool {
    package
        .dependencies
        .iter()
        .any(|dependency| dependency.optional && dependency.key() == key)
}

impl CargoMetadata {
    /// The features of the root and of each first-party package under
    /// `crates_root`, as Cargo's resolver 2 builds them for the runtime:
    /// only requests along normal dependency edges count. `cargo metadata`
    /// unifies a package's features across normal, build and dev edges, while
    /// the resolver builds build-dependencies with their own features.
    pub(super) fn normal_edge_features(
        &self,
        crates_root: &Path,
    ) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
        let root = self.root_package()?;
        let mut requested = BTreeMap::from([(
            root.id.clone(),
            self.node(&root.id)?.features.iter().cloned().collect::<BTreeSet<_>>(),
        )]);
        loop {
            let mut grew = false;
            for (id, values) in requested.clone() {
                let package = self.package(&id)?;
                let activation = Activation::expand(package, &values)?;
                for dependency in package.dependencies.iter().filter(|dependency| dependency.is_normal()) {
                    let Some(values) = activation.requests(dependency) else {
                        continue;
                    };
                    let Some(target) = self.first_party_normal_dependency(package, &dependency.name, crates_root)?
                    else {
                        continue;
                    };
                    match requested.get_mut(&target.id) {
                        Some(existing) => {
                            let before = existing.len();
                            existing.extend(values);
                            grew |= existing.len() > before;
                        }
                        None => {
                            requested.insert(target.id.clone(), values);
                            grew = true;
                        }
                    }
                }
            }
            if !grew {
                break;
            }
        }
        requested
            .into_iter()
            .map(|(id, values)| {
                let features = Activation::expand(self.package(&id)?, &values)?.features;
                Ok((id, features))
            })
            .collect()
    }

    /// The resolved first-party package behind an enabled normal dependency,
    /// or `None` when it resolves outside `crates_root`.
    fn first_party_normal_dependency(
        &self,
        package: &MetadataPackage,
        name: &str,
        crates_root: &Path,
    ) -> Result<Option<&MetadataPackage>, String> {
        let mut resolved = Vec::new();
        for dependency in self
            .node(&package.id)?
            .deps
            .iter()
            .filter(|dependency| dependency.is_normal())
        {
            let candidate = self.package(&dependency.pkg)?;
            if candidate.name == name {
                resolved.push(candidate);
            }
        }
        if resolved.is_empty() {
            return Err(format!(
                "`{}` enables normal dependency `{name}`, which its resolve node omits",
                package.name
            ));
        }
        let first_party = resolved
            .iter()
            .filter(|candidate| candidate.manifest_path.starts_with(crates_root))
            .collect::<Vec<_>>();
        match (first_party.as_slice(), resolved.len()) {
            ([], _) => Ok(None),
            ([candidate], 1) => Ok(Some(candidate)),
            _ => Err(format!(
                "`{}` resolves {} normal `{name}` dependencies, expected one",
                package.name,
                resolved.len()
            )),
        }
    }
}
