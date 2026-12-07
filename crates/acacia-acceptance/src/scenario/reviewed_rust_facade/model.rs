use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
};

use serde::Deserialize;

const PROBE_PACKAGE: &str = "acacia-rust-facade-probe";
const FACADE_PACKAGE: &str = "acacia";

mod normal_features;
mod provenance;
#[cfg(test)]
#[path = "../../tests/scenario/reviewed_rust_facade/model/mod.rs"]
mod tests;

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

impl MetadataNodeDependency {
    fn is_normal(&self) -> bool {
        self.dep_kinds.is_empty()
            || self
                .dep_kinds
                .iter()
                .any(|kind| kind.kind.as_deref().is_none_or(|kind| kind == "normal"))
    }
}

impl CargoMetadata {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let metadata = serde_json::from_slice::<Self>(bytes)
            .map_err(|error| format!("decode retained Cargo metadata JSON: {error}"))?;
        metadata.validate()?;
        Ok(metadata)
    }

    pub(super) fn require_only_direct_first_party_dependency(&self, crates_root: &Path) -> Result<(), String> {
        let names = self
            .direct_normal_packages()?
            .into_iter()
            .filter(|package| package.manifest_path.starts_with(crates_root))
            .map(|package| package.name.as_str())
            .collect::<BTreeSet<_>>();
        let expected = BTreeSet::from([FACADE_PACKAGE]);
        if names == expected {
            Ok(())
        } else {
            Err(format!(
                "direct first-party dependencies were {names:?}, expected {expected:?}"
            ))
        }
    }

    pub(super) fn require_core_purity(&self, crates_root: &Path) -> Result<(), String> {
        let normal_features = self.normal_edge_features(crates_root)?;
        let optional = self.optional_facade_packages()?;
        let closure = self.normal_closure_package_names_with(Some(&normal_features))?;
        let activated_optional = optional.intersection(&closure).cloned().collect::<Vec<_>>();
        if !activated_optional.is_empty() {
            return Err(format!(
                "core closure activated optional facade packages {activated_optional:?}"
            ));
        }
        self.require_feature_and_package_purity_with(crates_root, &normal_features)
    }

    pub(super) fn require_default_projection(&self) -> Result<(), String> {
        self.require_exact_facade_features(DEFAULT_FACADE_PROJECTION)
    }

    pub(super) fn require_reviewed_surface_features(&self) -> Result<(), String> {
        self.require_exact_facade_features(REVIEWED_FACADE_FEATURES)
    }

    pub(super) fn require_dimension_closure(
        &self,
        required: &BTreeSet<String>,
        forbidden: &BTreeSet<String>,
    ) -> Result<(), String> {
        let features = self.active_facade_features()?;
        let packages = self.normal_closure_package_names()?;
        let mut missing = Vec::new();
        for name in required {
            let feature_packages = self.facade_feature_package_names(name)?;
            if !features.contains(name) || !feature_packages.is_subset(&packages) {
                missing.push(name.clone());
            }
        }
        if !missing.is_empty() {
            return Err(format!(
                "required dimension features or packages were absent: {missing:?}"
            ));
        }
        let mut active_feature_packages = BTreeSet::new();
        for feature in &features {
            active_feature_packages.extend(self.facade_feature_package_names(feature)?);
        }
        let mut present = Vec::new();
        for name in forbidden {
            let feature_packages = self.facade_feature_package_names(name)?;
            let has_forbidden_package = feature_packages
                .difference(&active_feature_packages)
                .any(|package| packages.contains(package));
            if features.contains(name) || has_forbidden_package {
                present.push(name.clone());
            }
        }
        if present.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "forbidden dimension features or packages were present: {present:?}"
            ))
        }
    }

    pub(super) fn require_dimension_required(&self, required: &BTreeSet<String>) -> Result<(), String> {
        self.require_dimension_closure(required, &BTreeSet::new())
    }

    pub(super) fn require_dimension_forbidden(&self, forbidden: &BTreeSet<String>) -> Result<(), String> {
        self.require_dimension_closure(&BTreeSet::new(), forbidden)
    }

    pub(super) fn require_prerequisites(&self, selected: &str, expected: &BTreeSet<String>) -> Result<(), String> {
        let mut actual = self.active_facade_features()?;
        if !actual.remove(selected) {
            return Err(format!("selected facade feature `{selected}` was not activated"));
        }
        if &actual == expected {
            Ok(())
        } else {
            Err(format!(
                "activated reviewed prerequisites were {actual:?}, expected {expected:?}"
            ))
        }
    }

    pub(super) fn require_feature_and_package_purity(&self, crates_root: &Path) -> Result<(), String> {
        let normal_features = self.normal_edge_features(crates_root)?;
        self.require_feature_and_package_purity_with(crates_root, &normal_features)
    }

    fn require_feature_and_package_purity_with(
        &self,
        crates_root: &Path,
        normal_features: &BTreeMap<String, BTreeSet<String>>,
    ) -> Result<(), String> {
        let mut violations = Vec::new();
        let root_id = self.root_package()?.id.as_str();
        for package in self.normal_closure_packages_with(Some(normal_features))? {
            if package.id.as_str() == root_id || !package.name.starts_with("acacia") {
                continue;
            }
            if forbidden_package(&package.name) {
                violations.push(format!("package {}", package.name));
            }
            if !package.manifest_path.starts_with(crates_root) {
                continue;
            }
            // A package that only build-dependency features pull into the
            // unified graph is not built for the runtime; its unified
            // features stay checked, which can only over-report.
            let features = match normal_features.get(&package.id) {
                Some(features) => features.clone(),
                None => self.node(&package.id)?.features.iter().cloned().collect(),
            };
            for feature in &features {
                if forbidden_feature(feature)
                    && !RUNTIME_AUTHORING_DATA.contains(&(package.name.as_str(), feature.as_str()))
                {
                    violations.push(format!("{}/{}", package.name, feature));
                }
            }
        }
        if violations.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "normal dependency closure activated forbidden lanes: {violations:?}"
            ))
        }
    }

    fn validate(&self) -> Result<(), String> {
        let mut package_ids = BTreeSet::new();
        for package in &self.packages {
            if !package_ids.insert(package.id.as_str()) {
                return Err(format!("retained Cargo metadata repeated package ID `{}`", package.id));
            }
        }
        let resolve = self.resolve()?;
        let mut node_ids = BTreeSet::new();
        for node in &resolve.nodes {
            if !node_ids.insert(node.id.as_str()) {
                return Err(format!("retained Cargo metadata repeated resolve node `{}`", node.id));
            }
            self.package(&node.id)?;
            for dependency in &node.deps {
                self.package(&dependency.pkg)?;
            }
        }
        let root = self.root_package()?;
        if root.name != PROBE_PACKAGE {
            return Err(format!(
                "retained Cargo metadata root was `{}`, expected `{PROBE_PACKAGE}`",
                root.name
            ));
        }
        self.facade_package()?;
        self.normal_closure_ids().map(|_| ())
    }

    fn resolve(&self) -> Result<&MetadataResolve, String> {
        self.resolve
            .as_ref()
            .ok_or_else(|| "retained Cargo metadata omitted its resolve graph".to_owned())
    }

    fn root_package(&self) -> Result<&MetadataPackage, String> {
        let root = self
            .resolve()?
            .root
            .as_ref()
            .ok_or_else(|| "retained Cargo metadata resolve graph omitted its root".to_owned())?;
        self.package(root)
    }

    fn facade_package(&self) -> Result<&MetadataPackage, String> {
        let facade_ids = self
            .direct_normal_packages()?
            .into_iter()
            .filter(|package| package.name == FACADE_PACKAGE)
            .map(|package| package.id.as_str())
            .collect::<Vec<_>>();
        let [facade_id] = facade_ids.as_slice() else {
            return Err(format!(
                "probe root must resolve exactly one direct `{FACADE_PACKAGE}` package, found {facade_ids:?}"
            ));
        };
        self.package(facade_id)
    }

    fn package(&self, id: &str) -> Result<&MetadataPackage, String> {
        self.packages
            .iter()
            .find(|package| package.id == id)
            .ok_or_else(|| format!("retained Cargo metadata references unknown package `{id}`"))
    }

    fn node(&self, id: &str) -> Result<&MetadataNode, String> {
        self.resolve()?
            .nodes
            .iter()
            .find(|node| node.id == id)
            .ok_or_else(|| format!("retained Cargo metadata omits resolve node `{id}`"))
    }

    fn direct_normal_packages(&self) -> Result<Vec<&MetadataPackage>, String> {
        self.node(&self.root_package()?.id)?
            .deps
            .iter()
            .filter(|dependency| dependency.is_normal())
            .map(|dependency| self.package(&dependency.pkg))
            .collect()
    }

    fn normal_closure_ids(&self) -> Result<BTreeSet<String>, String> {
        self.normal_closure_ids_with(None)
    }

    fn normal_closure_ids_with(
        &self,
        normal_features: Option<&BTreeMap<String, BTreeSet<String>>>,
    ) -> Result<BTreeSet<String>, String> {
        let root_id = self.root_package()?.id.clone();
        let mut closure = BTreeSet::from([root_id.clone()]);
        let mut queue = VecDeque::from([root_id]);
        while let Some(id) = queue.pop_front() {
            let package = self.package(&id)?;
            let node = self.node(&id)?;
            let features = normal_features
                .and_then(|map| map.get(&id).cloned())
                .unwrap_or_else(|| node.features.iter().cloned().collect());
            let activation = normal_features::Activation::expand_node(package, &features)?;
            for dependency in node.deps.iter().filter(|dependency| dependency.is_normal()) {
                let target = self.package(&dependency.pkg)?;
                if activation.enables_normal_dependency(package, &target.name) && closure.insert(dependency.pkg.clone())
                {
                    queue.push_back(dependency.pkg.clone());
                }
            }
        }
        Ok(closure)
    }

    fn closure_ids(&self, includes: impl Fn(&MetadataNodeDependency) -> bool) -> Result<BTreeSet<String>, String> {
        let root_id = self.root_package()?.id.clone();
        let mut closure = BTreeSet::from([root_id.clone()]);
        let mut queue = VecDeque::from([root_id]);
        while let Some(id) = queue.pop_front() {
            for dependency in self.node(&id)?.deps.iter().filter(|dependency| includes(dependency)) {
                if closure.insert(dependency.pkg.clone()) {
                    queue.push_back(dependency.pkg.clone());
                }
            }
        }
        Ok(closure)
    }

    fn normal_closure_packages_with(
        &self,
        normal_features: Option<&BTreeMap<String, BTreeSet<String>>>,
    ) -> Result<Vec<&MetadataPackage>, String> {
        self.normal_closure_ids_with(normal_features)?
            .iter()
            .map(|id| self.package(id))
            .collect()
    }

    fn normal_closure_package_names(&self) -> Result<BTreeSet<String>, String> {
        self.normal_closure_package_names_with(None)
    }

    fn normal_closure_package_names_with(
        &self,
        normal_features: Option<&BTreeMap<String, BTreeSet<String>>>,
    ) -> Result<BTreeSet<String>, String> {
        Ok(self
            .normal_closure_packages_with(normal_features)?
            .into_iter()
            .map(|package| package.name.clone())
            .collect())
    }

    fn active_facade_features(&self) -> Result<BTreeSet<String>, String> {
        Ok(self
            .node(&self.facade_package()?.id)?
            .features
            .iter()
            .filter(|feature| feature.starts_with("acacia-"))
            .cloned()
            .collect())
    }

    fn facade_feature_package_names(&self, feature: &str) -> Result<BTreeSet<String>, String> {
        let facade = self.facade_package()?;
        let dependencies = facade
            .dependencies
            .iter()
            .map(|dependency| {
                (
                    dependency.rename.as_deref().unwrap_or(&dependency.name),
                    dependency.name.as_str(),
                )
            })
            .collect::<BTreeMap<_, _>>();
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
                .ok_or_else(|| format!("facade Cargo metadata omitted feature definition `{feature}`"))?;
            for entry in entries {
                if let Some(dependency) = entry.strip_prefix("dep:") {
                    let package = dependencies.get(dependency).ok_or_else(|| {
                        format!("facade feature `{feature}` references unknown dependency `{dependency}`")
                    })?;
                    packages.insert((*package).to_owned());
                } else if !entry.contains('/') && facade.features.contains_key(entry) {
                    pending.push_back(entry.clone());
                }
            }
        }
        Ok(packages)
    }

    fn optional_facade_packages(&self) -> Result<BTreeSet<String>, String> {
        Ok(self
            .facade_package()?
            .dependencies
            .iter()
            .filter(|dependency| dependency.optional && dependency.kind.as_deref().is_none_or(|kind| kind == "normal"))
            .map(|dependency| dependency.name.clone())
            .collect())
    }

    fn require_exact_facade_features(&self, expected: &[&str]) -> Result<(), String> {
        let expected = expected
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect::<BTreeSet<_>>();
        let actual = self.active_facade_features()?;
        if actual == expected {
            Ok(())
        } else {
            Err(format!(
                "activated facade features were {actual:?}, expected {expected:?}"
            ))
        }
    }
}

// acacia-video's `ui` feature registers the package's `<video>` element
// description, which its `authoring` feature carries as data only, with the
// runtime UI package registry.
const RUNTIME_AUTHORING_DATA: &[(&str, &str)] = &[("acacia-video", "authoring")];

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

#[derive(Clone, Copy, Debug)]
pub(super) struct DualDimensionOutput {
    y_2d: f64,
    y_3d: f64,
    cross_2d_has_3d: bool,
    cross_3d_has_2d: bool,
}

impl DualDimensionOutput {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|error| format!("dual-dimension probe stdout was not UTF-8: {error}"))?;
        let line = text
            .strip_suffix('\n')
            .ok_or_else(|| "dual-dimension probe stdout lacked its exact final newline".to_owned())?;
        if line.contains('\n') || line.contains('\r') {
            return Err(format!(
                "dual-dimension probe emitted unexpected additional stdout: {text:?}"
            ));
        }
        let fields = line
            .split(';')
            .map(|field| {
                field
                    .split_once('=')
                    .ok_or_else(|| format!("malformed dual-dimension field `{field}`"))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        if fields.len() != 4 {
            return Err(format!(
                "dual-dimension probe emitted {} distinct fields, expected 4",
                fields.len()
            ));
        }
        let y_2d = parse_finite(fields.get("y2d"), "y2d")?;
        let y_3d = parse_finite(fields.get("y3d"), "y3d")?;
        let cross_2d_has_3d = parse_bool(fields.get("cross2d3d"), "cross2d3d")?;
        let cross_3d_has_2d = parse_bool(fields.get("cross3d2d"), "cross3d2d")?;
        Ok(Self {
            y_2d,
            y_3d,
            cross_2d_has_3d,
            cross_3d_has_2d,
        })
    }

    pub(super) fn require_both_fell(self) -> Result<(), String> {
        if self.y_2d < 10.0 && self.y_3d < 10.0 {
            Ok(())
        } else {
            Err(format!(
                "authored height was 10, observed y2d={} and y3d={}",
                self.y_2d, self.y_3d
            ))
        }
    }

    pub(super) fn require_matching_fall_distance(self) -> Result<(), String> {
        let difference = ((10.0 - self.y_2d) - (10.0 - self.y_3d)).abs();
        if difference <= 0.1 {
            Ok(())
        } else {
            Err(format!(
                "2D and 3D fall distances differed by {difference} world units, exceeding 0.1"
            ))
        }
    }

    pub(super) fn require_world_isolation(self) -> Result<(), String> {
        if !self.cross_2d_has_3d && !self.cross_3d_has_2d {
            Ok(())
        } else {
            Err(format!(
                "cross-world membership was cross2d3d={} and cross3d2d={}",
                self.cross_2d_has_3d, self.cross_3d_has_2d
            ))
        }
    }
}

fn parse_finite(value: Option<&&str>, name: &str) -> Result<f64, String> {
    let value = value.ok_or_else(|| format!("dual-dimension probe omitted `{name}`"))?;
    let parsed = value
        .parse::<f64>()
        .map_err(|error| format!("dual-dimension `{name}` value `{value}` was invalid: {error}"))?;
    if parsed.is_finite() {
        Ok(parsed)
    } else {
        Err(format!("dual-dimension `{name}` value `{value}` was not finite"))
    }
}

fn parse_bool(value: Option<&&str>, name: &str) -> Result<bool, String> {
    match value.copied() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(value) => Err(format!(
            "dual-dimension `{name}` value `{value}` was not a canonical boolean"
        )),
        None => Err(format!("dual-dimension probe omitted `{name}`")),
    }
}
