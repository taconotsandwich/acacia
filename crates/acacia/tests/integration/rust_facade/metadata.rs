use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

const PROBE_PACKAGE: &str = "acacia-rust-facade-probe";
const FACADE_PACKAGE: &str = "acacia";

// Ordering follows the facade surface catalog and matches crates/acacia/Cargo.toml.
pub(super) const REVIEWED_FACADE_FEATURES: &[&str] = &[
    "acacia-animation2d",
    "acacia-animation3d",
    "acacia-audio",
    "acacia-behavior",
    "acacia-cameras",
    "acacia-cloth",
    "acacia-collections",
    "acacia-compute",
    "acacia-core",
    "acacia-environment3d",
    "acacia-graph",
    "acacia-http-server",
    "acacia-input",
    "acacia-lighting2d",
    "acacia-navigation",
    "acacia-navigation2d",
    "acacia-navigation3d",
    "acacia-networking",
    "acacia-particles2d",
    "acacia-particles3d",
    "acacia-physics2d",
    "acacia-physics3d",
    "acacia-post",
    "acacia-rendering",
    "acacia-rendering2d",
    "acacia-rendering3d",
    "acacia-persistence",
    "acacia-terrain2d",
    "acacia-terrain3d",
    "acacia-tilemap",
    "acacia-tilemap3d",
    "acacia-timeline",
    "acacia-tweening",
    "acacia-ui",
    "acacia-video",
    "acacia-water",
    "acacia-window",
];

const DEFAULT_FACADE_PROJECTION: &[&str] = &[
    "acacia-core",
    "acacia-input",
    "acacia-post",
    "acacia-rendering",
    "acacia-rendering3d",
    "acacia-window",
];

// acacia-video's `ui` feature registers its <video> descriptor through `authoring` data only.
const RUNTIME_AUTHORING_DATA: &[(&str, &str)] = &[("acacia-video", "authoring")];

#[derive(Debug, Deserialize)]
pub(super) struct CargoMetadata {
    packages: Vec<MetadataPackage>,
    resolve: Option<MetadataResolve>,
}

#[derive(Debug, Deserialize)]
struct MetadataPackage {
    id: String,
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<MetadataDependency>,
    features: BTreeMap<String, Vec<String>>,
    targets: Vec<MetadataTarget>,
}

#[derive(Debug, Deserialize)]
struct MetadataTarget {
    src_path: PathBuf,
}

#[derive(Debug, Deserialize)]
struct MetadataDependency {
    name: String,
    kind: Option<String>,
    optional: bool,
    rename: Option<String>,
    features: Vec<String>,
    uses_default_features: bool,
}

#[derive(Debug, Deserialize)]
struct MetadataResolve {
    root: Option<String>,
    nodes: Vec<MetadataNode>,
}

#[derive(Debug, Deserialize)]
struct MetadataNode {
    id: String,
    deps: Vec<MetadataNodeDependency>,
    features: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct MetadataNodeDependency {
    pkg: String,
    dep_kinds: Vec<MetadataDependencyKind>,
}

#[derive(Debug, Deserialize)]
struct MetadataDependencyKind {
    kind: Option<String>,
}

impl MetadataDependency {
    fn key(&self) -> &str {
        self.rename.as_deref().unwrap_or(&self.name)
    }

    fn is_normal(&self) -> bool {
        self.kind.as_deref().is_none_or(|kind| kind == "normal")
    }
}

impl MetadataNodeDependency {
    fn is_normal(&self) -> bool {
        self.dep_kinds.is_empty()
            || self
                .dep_kinds
                .iter()
                .any(|kind| kind.kind.as_deref().is_none_or(|kind| kind == "normal"))
    }

    fn is_compilation(&self) -> bool {
        self.dep_kinds.is_empty()
            || self.dep_kinds.iter().any(|kind| {
                kind.kind
                    .as_deref()
                    .is_none_or(|kind| matches!(kind, "normal" | "build"))
            })
    }
}

/// Feature activation inside one package along resolved normal edges only.
#[derive(Default)]
struct Activation {
    features: BTreeSet<String>,
    dependencies: BTreeSet<String>,
    strong: BTreeMap<String, BTreeSet<String>>,
    weak: BTreeMap<String, BTreeSet<String>>,
}

impl Activation {
    fn expand(package: &MetadataPackage, requested: &BTreeSet<String>) -> Self {
        let mut activation = Self::default();
        let mut pending = requested.iter().cloned().collect::<Vec<_>>();
        while let Some(value) = pending.pop() {
            if let Some(dep) = value.strip_prefix("dep:") {
                activation.dependencies.insert(dep.to_owned());
            } else if let Some((dep, feature)) = value.split_once('/') {
                if let Some(dep) = dep.strip_suffix('?') {
                    activation
                        .weak
                        .entry(dep.to_owned())
                        .or_default()
                        .insert(feature.to_owned());
                    continue;
                }
                if optional_dependency(package, dep) {
                    activation.dependencies.insert(dep.to_owned());
                    if package.features.contains_key(dep) {
                        pending.push(dep.to_owned());
                    }
                }
                activation
                    .strong
                    .entry(dep.to_owned())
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
                    None => panic!("`{}` was requested with undefined feature `{value}`", package.name),
                }
            }
        }
        activation
    }

    fn enables_normal_dependency(&self, package: &MetadataPackage, target_name: &str) -> bool {
        package.dependencies.iter().any(|dep| {
            dep.is_normal() && dep.name == target_name && (!dep.optional || self.dependencies.contains(dep.key()))
        })
    }

    fn requests(&self, dep: &MetadataDependency) -> Option<BTreeSet<String>> {
        let key = dep.key();
        if dep.optional && !self.dependencies.contains(key) {
            return None;
        }
        let mut requests = dep.features.iter().cloned().collect::<BTreeSet<_>>();
        if dep.uses_default_features {
            requests.insert("default".to_owned());
        }
        for requested in [self.strong.get(key), self.weak.get(key)].into_iter().flatten() {
            requests.extend(requested.iter().cloned());
        }
        Some(requests)
    }
}

fn optional_dependency(package: &MetadataPackage, key: &str) -> bool {
    package.dependencies.iter().any(|dep| dep.optional && dep.key() == key)
}

impl CargoMetadata {
    pub(super) fn parse(bytes: &[u8]) -> Self {
        let metadata: Self = serde_json::from_slice(bytes).expect("decode Cargo metadata JSON");
        metadata.validate();
        metadata
    }

    pub(super) fn assert_repository_first_party_provenance(&self, crates_root: &Path) {
        let canonical_root = fs::canonicalize(crates_root).expect("canonicalize crates root");
        assert!(
            canonical_root.is_dir(),
            "crates root {} is missing",
            canonical_root.display()
        );
        let root_id = self.root_package().id.as_str();
        let mut invalid = Vec::new();
        for id in self.closure_ids(MetadataNodeDependency::is_compilation) {
            let package = self.package(&id);
            if package.id == root_id || !is_first_party_package(&package.name) {
                continue;
            }
            validate_package_provenance(package, &canonical_root, &mut invalid);
        }
        assert!(
            invalid.is_empty(),
            "linked first-party implementations lacked engine-crate provenance: {invalid:?}"
        );
    }

    pub(super) fn assert_only_direct_first_party_dependency(&self, crates_root: &Path) {
        let canonical_root = fs::canonicalize(crates_root).expect("canonicalize crates root");
        let names = self
            .direct_normal_packages()
            .into_iter()
            .filter(|package| is_under_root(&package.manifest_path, &canonical_root))
            .map(|package| package.name.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            names,
            BTreeSet::from([FACADE_PACKAGE]),
            "unexpected direct first-party dependencies"
        );
    }

    pub(super) fn assert_core_purity(&self, crates_root: &Path) {
        let normal_features = self.normal_edge_features(crates_root);
        let optional = self.optional_facade_packages();
        let closure = self.normal_closure_package_names_with(Some(&normal_features));
        let activated = optional.intersection(&closure).cloned().collect::<Vec<_>>();
        assert!(
            activated.is_empty(),
            "core closure activated optional facade packages: {activated:?}"
        );
        self.assert_feature_and_package_purity_with(crates_root, &normal_features);
    }

    pub(super) fn assert_default_projection(&self) {
        self.assert_exact_facade_features(DEFAULT_FACADE_PROJECTION);
    }

    pub(super) fn assert_reviewed_surface_features(&self) {
        self.assert_exact_facade_features(REVIEWED_FACADE_FEATURES);
    }

    pub(super) fn assert_dimension_closure(&self, required: &[&str], forbidden: &[&str]) {
        let active = self.active_facade_features();
        let closure = self.normal_closure_package_names_with(None);
        for &name in required {
            let feature_packages = self.facade_feature_package_names(name);
            assert!(
                active.contains(name),
                "required dimension feature `{name}` was inactive: {active:?}"
            );
            assert!(
                feature_packages.is_subset(&closure),
                "required packages for `{name}` missing from closure: {:?}",
                feature_packages.difference(&closure).collect::<Vec<_>>()
            );
        }
        let mut active_feature_packages = BTreeSet::new();
        for feature in &active {
            active_feature_packages.extend(self.facade_feature_package_names(feature));
        }
        for &name in forbidden {
            assert!(
                !active.contains(name),
                "forbidden dimension feature `{name}` was active: {active:?}"
            );
            let exclusive_present: Vec<_> = self
                .facade_feature_package_names(name)
                .difference(&active_feature_packages)
                .filter(|package| closure.contains(*package))
                .cloned()
                .collect();
            assert!(
                exclusive_present.is_empty(),
                "forbidden dimension feature `{name}` pulled packages into closure: {exclusive_present:?}"
            );
        }
    }

    pub(super) fn assert_feature_and_package_purity(&self, crates_root: &Path) {
        let normal_features = self.normal_edge_features(crates_root);
        self.assert_feature_and_package_purity_with(crates_root, &normal_features);
    }

    fn assert_feature_and_package_purity_with(
        &self,
        crates_root: &Path,
        normal_features: &BTreeMap<String, BTreeSet<String>>,
    ) {
        let canonical_root = fs::canonicalize(crates_root).expect("canonicalize crates root");
        let root_id = self.root_package().id.as_str();
        let mut violations = Vec::new();
        for id in self.normal_closure_ids_with(Some(normal_features)) {
            let package = self.package(&id);
            if package.id == root_id || !package.name.starts_with("acacia") {
                continue;
            }
            if forbidden_package(&package.name) {
                violations.push(format!("package {}", package.name));
            }
            if !is_under_root(&package.manifest_path, &canonical_root) {
                continue;
            }
            let features = normal_features
                .get(&package.id)
                .cloned()
                .unwrap_or_else(|| self.node(&package.id).features.iter().cloned().collect());
            for feature in &features {
                if forbidden_feature(feature)
                    && !RUNTIME_AUTHORING_DATA.contains(&(package.name.as_str(), feature.as_str()))
                {
                    violations.push(format!("{}/{}", package.name, feature));
                }
            }
        }
        assert!(
            violations.is_empty(),
            "normal dependency closure activated forbidden lanes: {violations:?}"
        );
    }

    // Cargo metadata unifies normal and build features; walk normal edges directly.
    fn normal_edge_features(&self, crates_root: &Path) -> BTreeMap<String, BTreeSet<String>> {
        let canonical_root = fs::canonicalize(crates_root).expect("canonicalize crates root");
        let root = self.root_package();
        let mut requested = BTreeMap::from([(
            root.id.clone(),
            self.node(&root.id).features.iter().cloned().collect::<BTreeSet<_>>(),
        )]);
        loop {
            let mut grew = false;
            for (id, values) in requested.clone() {
                let package = self.package(&id);
                let activation = Activation::expand(package, &values);
                for dep in package.dependencies.iter().filter(|dep| dep.is_normal()) {
                    let Some(values) = activation.requests(dep) else {
                        continue;
                    };
                    let Some(target) = self.first_party_normal_dependency(package, &dep.name, &canonical_root) else {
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
                let features = Activation::expand(self.package(&id), &values).features;
                (id, features)
            })
            .collect()
    }

    fn first_party_normal_dependency(
        &self,
        package: &MetadataPackage,
        name: &str,
        canonical_root: &Path,
    ) -> Option<&MetadataPackage> {
        let resolved: Vec<_> = self
            .node(&package.id)
            .deps
            .iter()
            .filter(|dep| dep.is_normal())
            .map(|dep| self.package(&dep.pkg))
            .filter(|candidate| candidate.name == name)
            .collect();
        assert!(
            !resolved.is_empty(),
            "`{}` omitted resolved normal dep `{name}`",
            package.name
        );
        let first_party: Vec<_> = resolved
            .iter()
            .copied()
            .filter(|candidate| is_under_root(&candidate.manifest_path, canonical_root))
            .collect();
        match (first_party.as_slice(), resolved.len()) {
            ([], _) => None,
            ([candidate], 1) => Some(candidate),
            _ => panic!("`{}` resolved {} normal `{name}` deps", package.name, resolved.len()),
        }
    }

    fn validate(&self) {
        let resolve = self.resolve.as_ref().expect("metadata resolve graph");
        for node in &resolve.nodes {
            self.package(&node.id);
            for dep in &node.deps {
                self.package(&dep.pkg);
            }
        }
        let root = self.root_package();
        assert_eq!(root.name, PROBE_PACKAGE, "unexpected probe root package");
        self.facade_package();
        self.normal_closure_ids_with(None);
    }

    fn root_package(&self) -> &MetadataPackage {
        let root = self
            .resolve
            .as_ref()
            .and_then(|resolve| resolve.root.as_ref())
            .expect("metadata resolve root");
        self.package(root)
    }

    fn facade_package(&self) -> &MetadataPackage {
        let facade_ids: Vec<_> = self
            .direct_normal_packages()
            .into_iter()
            .filter(|package| package.name == FACADE_PACKAGE)
            .map(|package| package.id.as_str())
            .collect();
        let [facade_id] = facade_ids.as_slice() else {
            panic!("expected one direct `{FACADE_PACKAGE}` dependency, found {facade_ids:?}");
        };
        self.package(facade_id)
    }

    fn package(&self, id: &str) -> &MetadataPackage {
        self.packages
            .iter()
            .find(|package| package.id == id)
            .unwrap_or_else(|| panic!("metadata missing package `{id}`"))
    }

    fn node(&self, id: &str) -> &MetadataNode {
        self.resolve
            .as_ref()
            .expect("metadata resolve graph")
            .nodes
            .iter()
            .find(|node| node.id == id)
            .unwrap_or_else(|| panic!("metadata missing node `{id}`"))
    }

    fn direct_normal_packages(&self) -> Vec<&MetadataPackage> {
        self.node(&self.root_package().id)
            .deps
            .iter()
            .filter(|dep| dep.is_normal())
            .map(|dep| self.package(&dep.pkg))
            .collect()
    }

    fn normal_closure_ids_with(
        &self,
        normal_features: Option<&BTreeMap<String, BTreeSet<String>>>,
    ) -> BTreeSet<String> {
        let root_id = self.root_package().id.clone();
        let mut closure = BTreeSet::from([root_id.clone()]);
        let mut queue = VecDeque::from([root_id]);
        while let Some(id) = queue.pop_front() {
            let package = self.package(&id);
            let node = self.node(&id);
            let features = normal_features
                .and_then(|map| map.get(&id).cloned())
                .unwrap_or_else(|| node.features.iter().cloned().collect());
            let activation = Activation::expand(package, &features);
            for dep in node.deps.iter().filter(|dep| dep.is_normal()) {
                let target = self.package(&dep.pkg);
                if activation.enables_normal_dependency(package, &target.name) && closure.insert(dep.pkg.clone()) {
                    queue.push_back(dep.pkg.clone());
                }
            }
        }
        closure
    }

    fn closure_ids(&self, includes: impl Fn(&MetadataNodeDependency) -> bool) -> BTreeSet<String> {
        let root_id = self.root_package().id.clone();
        let mut closure = BTreeSet::from([root_id.clone()]);
        let mut queue = VecDeque::from([root_id]);
        while let Some(id) = queue.pop_front() {
            for dep in self.node(&id).deps.iter().filter(|dep| includes(dep)) {
                if closure.insert(dep.pkg.clone()) {
                    queue.push_back(dep.pkg.clone());
                }
            }
        }
        closure
    }

    fn normal_closure_package_names_with(
        &self,
        normal_features: Option<&BTreeMap<String, BTreeSet<String>>>,
    ) -> BTreeSet<String> {
        self.normal_closure_ids_with(normal_features)
            .iter()
            .map(|id| self.package(id).name.clone())
            .collect()
    }

    fn active_facade_features(&self) -> BTreeSet<String> {
        self.node(&self.facade_package().id)
            .features
            .iter()
            .filter(|feature| feature.starts_with("acacia-"))
            .cloned()
            .collect()
    }

    fn facade_feature_package_names(&self, feature: &str) -> BTreeSet<String> {
        let facade = self.facade_package();
        let deps: BTreeMap<&str, &str> = facade
            .dependencies
            .iter()
            .map(|dep| (dep.key(), dep.name.as_str()))
            .collect();
        let mut packages = BTreeSet::new();
        let mut visited = BTreeSet::new();
        let mut pending = VecDeque::from([feature.to_owned()]);
        while let Some(feature) = pending.pop_front() {
            if !visited.insert(feature.clone()) {
                continue;
            }
            let entries = facade
                .features
                .get(&feature)
                .unwrap_or_else(|| panic!("facade metadata omitted feature `{feature}`"));
            for entry in entries {
                if let Some(dep) = entry.strip_prefix("dep:") {
                    let package = deps
                        .get(dep)
                        .unwrap_or_else(|| panic!("facade feature `{feature}` references unknown `{dep}`"));
                    packages.insert((*package).to_owned());
                } else if !entry.contains('/') && facade.features.contains_key(entry) {
                    pending.push_back(entry.clone());
                }
            }
        }
        packages
    }

    fn optional_facade_packages(&self) -> BTreeSet<String> {
        self.facade_package()
            .dependencies
            .iter()
            .filter(|dep| dep.optional && dep.is_normal())
            .map(|dep| dep.name.clone())
            .collect()
    }

    fn assert_exact_facade_features(&self, expected: &[&str]) {
        let expected: BTreeSet<String> = expected.iter().map(|feature| (*feature).to_owned()).collect();
        let actual = self.active_facade_features();
        assert_eq!(actual, expected, "activated facade features differed");
    }
}

fn validate_package_provenance(package: &MetadataPackage, canonical_root: &Path, invalid: &mut Vec<String>) {
    let Ok(canonical_manifest) = fs::canonicalize(&package.manifest_path) else {
        invalid.push(format!(
            "{} manifest at {}",
            package.name,
            package.manifest_path.display()
        ));
        return;
    };
    if !canonical_manifest.starts_with(canonical_root) || !canonical_manifest.is_file() {
        invalid.push(format!("{} manifest at {}", package.name, canonical_manifest.display()));
        return;
    }
    let Some(package_root) = canonical_manifest.parent() else {
        invalid.push(format!("{} has no crate directory", package.name));
        return;
    };
    if package.targets.is_empty() {
        invalid.push(format!("{} declares no Cargo targets", package.name));
        return;
    }
    for target in &package.targets {
        match fs::canonicalize(&target.src_path) {
            Ok(source) if source.is_file() && source.starts_with(package_root) => {}
            _ => invalid.push(format!(
                "{} target source at {}",
                package.name,
                target.src_path.display()
            )),
        }
    }
}

fn is_under_root(manifest_path: &Path, canonical_root: &Path) -> bool {
    fs::canonicalize(manifest_path).is_ok_and(|path| path.starts_with(canonical_root))
}

fn is_first_party_package(package: &str) -> bool {
    package == FACADE_PACKAGE || package.starts_with("acacia-")
}

fn forbidden_package(package: &str) -> bool {
    package == "acacia-editor"
        || package.starts_with("acacia-editor-")
        || package == "acacia-script-cs"
        || package.contains("scripting-host")
        || package.contains("script-host")
}

fn forbidden_feature(feature: &str) -> bool {
    feature == "authoring"
        || feature.ends_with("-authoring")
        || feature == "editor"
        || feature.starts_with("editor-")
        || feature == "internal"
        || feature.starts_with("internal-")
        || matches!(feature, "csharp" | "script-cs" | "scripting-cs")
}

pub(super) struct DualDimensionOutput {
    y_2d: f64,
    y_3d: f64,
    cross_2d_has_3d: bool,
    cross_3d_has_2d: bool,
}

impl DualDimensionOutput {
    pub(super) fn parse(bytes: &[u8]) -> Self {
        let text = std::str::from_utf8(bytes).expect("dual-dimension stdout must be UTF-8");
        let line = text
            .strip_suffix('\n')
            .expect("dual-dimension stdout must end with a newline");
        assert!(
            !line.contains('\n') && !line.contains('\r'),
            "dual-dimension emitted unexpected lines: {text:?}"
        );
        let fields: BTreeMap<&str, &str> = line
            .split(';')
            .map(|field| field.split_once('=').expect("field=value format"))
            .collect();
        assert_eq!(fields.len(), 4, "expected 4 distinct fields in {line:?}");
        Self {
            y_2d: parse_finite(fields.get("y2d").copied(), "y2d"),
            y_3d: parse_finite(fields.get("y3d").copied(), "y3d"),
            cross_2d_has_3d: parse_bool(fields.get("cross2d3d").copied(), "cross2d3d"),
            cross_3d_has_2d: parse_bool(fields.get("cross3d2d").copied(), "cross3d2d"),
        }
    }

    pub(super) fn assert_isolated_equal_fall(&self) {
        assert!(
            self.y_2d < 10.0 && self.y_3d < 10.0,
            "expected both bodies to fall below y=10.0, got y2d={} y3d={}",
            self.y_2d,
            self.y_3d
        );
        let difference = ((10.0 - self.y_2d) - (10.0 - self.y_3d)).abs();
        assert!(
            difference <= 0.1,
            "2D and 3D fall distances differed by {difference}, exceeding 0.1"
        );
        assert!(
            !self.cross_2d_has_3d && !self.cross_3d_has_2d,
            "expected isolated worlds, got cross2d3d={} cross3d2d={}",
            self.cross_2d_has_3d,
            self.cross_3d_has_2d
        );
    }
}

fn parse_finite(value: Option<&str>, name: &str) -> f64 {
    let raw = value.unwrap_or_else(|| panic!("missing `{name}`"));
    let parsed: f64 = raw.parse().unwrap_or_else(|e| panic!("invalid `{name}` `{raw}`: {e}"));
    assert!(parsed.is_finite(), "`{name}` was not finite");
    parsed
}

fn parse_bool(value: Option<&str>, name: &str) -> bool {
    match value {
        Some("true") => true,
        Some("false") => false,
        other => panic!("invalid boolean `{name}`: {other:?}"),
    }
}
