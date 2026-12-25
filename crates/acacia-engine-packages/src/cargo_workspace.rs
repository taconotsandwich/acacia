//! The workspace crates a Cargo command compiles, read from the manifests and
//! resolved the way Cargo turns features on, without running Cargo.
//!
//! Every `[target.*]` table counts whatever the platform, as the manifest
//! model reads them, and a crate's features unify across its normal, build
//! and development edges: the model answers for every host at once.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, io,
    path::{Component, Path, PathBuf},
};

use crate::feature_sync::cargo_manifest::{
    CargoDependencyInfo, CargoManifestInfo, read_cargo_manifest_info_from_text, read_cargo_package_name,
    read_cargo_workspace_members,
};

#[derive(Debug, thiserror::Error)]
pub enum CargoWorkspaceError {
    #[error("read {}: {source}", path.display())]
    ReadManifest {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("parse {}: {source}", path.display())]
    ParseManifest {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("{} names no package", path.display())]
    MissingPackageName { path: PathBuf },
    #[error("{} has no [workspace]", path.display())]
    MissingWorkspaceTable { path: PathBuf },
    #[error(
        "workspace dependency {dependency} in {} has a local path, which members would inherit unseen",
        path.display()
    )]
    WorkspaceDependencyPath { dependency: String, path: PathBuf },
    #[error("{} lists no workspace members", path.display())]
    MissingWorkspaceMembers { path: PathBuf },
    #[error("workspace member {member} in {} is not one folder", path.display())]
    InvalidWorkspaceMember { member: String, path: PathBuf },
    #[error("dependency {dependency} in {} has unsupported TOML value {value}", path.display())]
    UnsupportedDependencyValue {
        dependency: String,
        path: PathBuf,
        value: String,
    },
    #[error(
        "dependency {dependency} in {} uses multiple local paths: {} and {}",
        path.display(),
        first.display(),
        second.display()
    )]
    ConflictingDependencyPaths {
        dependency: String,
        path: PathBuf,
        first: PathBuf,
        second: PathBuf,
    },
    #[error("{} has no [features] table", path.display())]
    MissingFeaturesTable { path: PathBuf },
    #[error("feature {feature} in {} is not an array", path.display())]
    FeatureNotArray { feature: String, path: PathBuf },
    #[error("feature {feature} in {} has a non-string entry", path.display())]
    FeatureEntryNotString { feature: String, path: PathBuf },
    #[error("two workspace members are named {name}")]
    DuplicateMember { name: String },
    #[error("{name} is not a workspace member")]
    UnknownMember { name: String },
    #[error("{crate_name} has no dependency {dependency}")]
    MissingDependency { crate_name: String, dependency: String },
    #[error("{crate_name} has no feature {feature}")]
    MissingFeature { crate_name: String, feature: String },
    #[error("no selected crate has feature {feature}")]
    NoSelectedCrateWithFeature { feature: String },
    #[error("no selected crate has dependency {dependency}")]
    NoSelectedCrateWithDependency { dependency: String },
}

/// The features a command asks of the crates it selects: Cargo's
/// `--features`, `--no-default-features` and `--all-features`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureSelection {
    pub default_features: bool,
    pub all_features: bool,
    /// One feature each: `feature` of every selected crate that has it,
    /// `crate/feature` of a selected crate, or `dependency/feature` and
    /// `dependency?/feature` of the selected crates that have that
    /// dependency.
    pub features: Vec<String>,
}

impl Default for FeatureSelection {
    fn default() -> Self {
        Self {
            default_features: true,
            all_features: false,
            features: Vec::new(),
        }
    }
}

/// A crate a command builds, or with `feature`, a feature on in it.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Enabled {
    pub(crate) crate_name: String,
    pub(crate) feature: Option<String>,
}

impl fmt::Display for Enabled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.feature {
            Some(feature) => write!(f, "{}/{feature}", self.crate_name),
            None => f.write_str(&self.crate_name),
        }
    }
}

/// Each crate and feature a command turns on, with what turned it on first:
/// `None` for what the command itself asks for.
#[derive(Debug)]
pub(crate) struct EnabledBy(BTreeMap<Enabled, Option<Enabled>>);

impl EnabledBy {
    pub(crate) fn parts(&self) -> impl Iterator<Item = &Enabled> {
        self.0.keys()
    }

    pub(crate) fn has_feature(&self, crate_name: &str, feature: &str) -> bool {
        self.0.contains_key(&Enabled {
            crate_name: crate_name.to_owned(),
            feature: Some(feature.to_owned()),
        })
    }

    /// What led to `part`, from what the command asks for to `part` itself.
    pub(crate) fn path<'a>(&'a self, part: &'a Enabled) -> Vec<&'a Enabled> {
        let mut path = vec![part];
        while let Some(cause) = self.0.get(path[path.len() - 1]).and_then(Option::as_ref) {
            path.push(cause);
        }
        path.reverse();
        path
    }
}

/// The workspace members by package name, each with its manifest model.
#[derive(Debug)]
pub struct CargoWorkspace {
    members: BTreeMap<String, CargoManifestInfo>,
    /// Each member by the path of its manifest, normalized.
    manifests: BTreeMap<PathBuf, String>,
}

impl CargoWorkspace {
    /// The workspace whose root manifest is in `root`.
    pub fn read(root: &Path) -> Result<Self, CargoWorkspaceError> {
        Self::read_with(root, |path| std::fs::read_to_string(path))
    }

    /// The workspace in `root`, each manifest's text from `read`: the members
    /// the root manifest lists and, as Cargo adds them, every crate inside
    /// `root` a member reaches by a `path` edge.
    pub fn read_with(
        root: &Path,
        mut read: impl FnMut(&Path) -> io::Result<String>,
    ) -> Result<Self, CargoWorkspaceError> {
        let root_manifest = root.join("Cargo.toml");
        let root_text = read(&root_manifest).map_err(|source| CargoWorkspaceError::ReadManifest {
            path: root_manifest.clone(),
            source,
        })?;
        let mut pending = read_cargo_workspace_members(&root_manifest, &root_text)?
            .into_iter()
            .map(|folder| root.join(folder).join("Cargo.toml"))
            .collect::<Vec<_>>();
        let inside = normalized(root);
        let mut members = BTreeMap::new();
        let mut manifests = BTreeMap::new();
        while let Some(path) = pending.pop() {
            // Cargo, too, takes `..` back without asking the file system.
            let path = normalized(&path);
            if manifests.contains_key(&path) {
                continue;
            }
            let text = read(&path).map_err(|source| CargoWorkspaceError::ReadManifest {
                path: path.clone(),
                source,
            })?;
            let name = read_cargo_package_name(&path, &text)?;
            let info = read_cargo_manifest_info_from_text(&path, &text)?;
            pending.extend(
                [&info.dependencies, &info.build_dependencies, &info.dev_dependencies]
                    .into_iter()
                    .flatten()
                    .filter_map(|(_, dependency)| dependency.path.clone())
                    .filter(|path| normalized(path).starts_with(&inside)),
            );
            if members.insert(name.clone(), info).is_some() {
                return Err(CargoWorkspaceError::DuplicateMember { name });
            }
            manifests.insert(path, name);
        }
        Ok(Self { members, manifests })
    }

    /// A workspace in a root that is not on disk: `members` are folders
    /// under `crates/`, each with the rest of its manifest after `[package]`,
    /// and `extra` follows the root manifest's member list.
    #[cfg(test)]
    pub(crate) fn fixture(extra: &str, members: &[(&str, &str)]) -> Result<Self, CargoWorkspaceError> {
        let root = Path::new("/fixture");
        let listed = members
            .iter()
            .map(|(name, _)| format!("\"crates/{name}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let mut files = BTreeMap::from([(
            root.join("Cargo.toml"),
            format!("[workspace]\nmembers = [{listed}]\n{extra}"),
        )]);
        for (name, manifest) in members {
            files.insert(
                root.join("crates").join(name).join("Cargo.toml"),
                format!("[package]\nname = \"{name}\"\n{manifest}"),
            );
        }
        Self::read_with(root, |path| {
            files
                .get(path)
                .cloned()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no {}", path.display())))
        })
    }

    /// The member whose manifest is `manifest`, with its manifest model.
    pub(crate) fn member_at(&self, manifest: &Path) -> Option<(&str, &CargoManifestInfo)> {
        let name = self.manifests.get(&normalized(manifest))?;
        self.members
            .get_key_value(name)
            .map(|(name, info)| (name.as_str(), info))
    }

    /// The manifest model of the member named `name`.
    pub(crate) fn member(&self, name: &str) -> Option<&CargoManifestInfo> {
        self.members.get(name)
    }

    /// The workspace crates Cargo compiles to build `selected` with
    /// `selection`, each with the features on in it. With `dev_dependencies`,
    /// as for tests, benches and examples, the selected crates' development
    /// dependencies build too.
    pub fn compiled_crates(
        &self,
        selected: &[&str],
        selection: &FeatureSelection,
        dev_dependencies: bool,
    ) -> Result<BTreeMap<String, BTreeSet<String>>, CargoWorkspaceError> {
        self.resolve(selected, selection, true, dev_dependencies, |_| false)
            .map(Resolution::into_features)
    }

    /// The workspace crates linked into what `selected` builds with
    /// `selection`, each with the features on in it, as if no feature
    /// `withheld` names existed: such a feature stays off, and so does what
    /// only it would turn on. Normal edges only: under resolver 2 and 3 a
    /// build dependency's features resolve apart from the crates it builds.
    pub(crate) fn linked_crates(
        &self,
        selected: &[&str],
        selection: &FeatureSelection,
        withheld: fn(&str) -> bool,
    ) -> Result<BTreeMap<String, BTreeSet<String>>, CargoWorkspaceError> {
        self.resolve(selected, selection, false, false, withheld)
            .map(Resolution::into_features)
    }

    /// What `selected` links with `selection`, over the edges
    /// [`Self::linked_crates`] follows, with what turned each part on.
    pub(crate) fn linked_by(
        &self,
        selected: &[&str],
        selection: &FeatureSelection,
    ) -> Result<EnabledBy, CargoWorkspaceError> {
        self.resolve(selected, selection, false, false, |_| false)
            .map(|resolution| EnabledBy(resolution.causes))
    }

    fn resolve(
        &self,
        selected: &[&str],
        selection: &FeatureSelection,
        build_dependencies: bool,
        dev_dependencies: bool,
        withheld: fn(&str) -> bool,
    ) -> Result<Resolution<'_>, CargoWorkspaceError> {
        let mut selected_members = Vec::new();
        for name in selected {
            let (name, _) = self
                .members
                .get_key_value(*name)
                .ok_or_else(|| CargoWorkspaceError::UnknownMember {
                    name: (*name).to_owned(),
                })?;
            selected_members.push(name.as_str());
        }
        let mut resolution = Resolution {
            workspace: self,
            build: build_dependencies,
            withheld,
            dev: if dev_dependencies {
                selected_members.iter().copied().collect()
            } else {
                BTreeSet::new()
            },
            features: BTreeMap::new(),
            linked: BTreeSet::new(),
            on: BTreeSet::new(),
            waiting: BTreeMap::new(),
            causes: BTreeMap::new(),
            cause: None,
        };
        for name in &selected_members {
            resolution.compile(name)?;
            if selection.all_features {
                let manifest = &self.members[*name];
                for feature in manifest
                    .features
                    .keys()
                    .map(String::as_str)
                    .chain(implicit_features(manifest))
                {
                    resolution.feature(name, feature)?;
                }
            } else if selection.default_features {
                resolution.feature(name, "default")?;
            }
        }
        for feature in &selection.features {
            resolution.request(&selected_members, feature)?;
        }
        Ok(resolution)
    }

    /// The member an edge reaches, if it is a path edge to one.
    pub(crate) fn edge_target(&self, dependency: &CargoDependencyInfo) -> Option<&str> {
        self.member_at(dependency.path.as_deref()?).map(|(name, _)| name)
    }
}

/// `path` without `.` and with each `..` taken back, as Cargo joins a
/// manifest's folder with an edge's `path`.
fn normalized(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir if matches!(normal.components().next_back(), Some(Component::Normal(_))) => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

/// The features Cargo makes of optional dependencies that no feature names
/// with `dep:`.
pub(crate) fn implicit_features(manifest: &CargoManifestInfo) -> impl Iterator<Item = &str> {
    let hidden = manifest
        .features
        .values()
        .flatten()
        .filter_map(|value| value.strip_prefix("dep:"))
        .collect::<BTreeSet<_>>();
    [&manifest.dependencies, &manifest.build_dependencies]
        .into_iter()
        .flatten()
        .filter(move |(name, dependency)| {
            dependency.optional && !hidden.contains(name.as_str()) && !manifest.features.contains_key(*name)
        })
        .map(|(name, _)| name.as_str())
}

fn has_feature(manifest: &CargoManifestInfo, feature: &str) -> bool {
    manifest.features.contains_key(feature) || implicit_features(manifest).any(|implicit| implicit == feature)
}

/// Which dependency table an edge is in.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Table {
    Normal,
    Build,
    Dev,
}

/// A feature a `dependency?/feature` value names, and the part whose value it
/// is.
struct Waiting {
    cause: Option<Enabled>,
    feature: String,
}

struct Resolution<'a> {
    workspace: &'a CargoWorkspace,
    /// Whether build dependencies build with the crates that have them.
    build: bool,
    /// The features that never turn on.
    withheld: fn(&str) -> bool,
    /// The crates whose development dependencies build.
    dev: BTreeSet<&'a str>,
    /// Each compiled crate with the features on in it.
    features: BTreeMap<&'a str, BTreeSet<String>>,
    /// The edges on: crate, table and dependency name.
    linked: BTreeSet<(&'a str, Table, String)>,
    /// The dependencies on, by crate and dependency name.
    on: BTreeSet<(&'a str, String)>,
    /// The features `dependency?/feature` values hold back until the
    /// dependency is on, by crate and dependency name.
    waiting: BTreeMap<(&'a str, String), Vec<Waiting>>,
    /// Each part on, with the part that turned it on first.
    causes: BTreeMap<Enabled, Option<Enabled>>,
    /// The part whose edges and values are being followed.
    cause: Option<Enabled>,
}

impl<'a> Resolution<'a> {
    fn into_features(self) -> BTreeMap<String, BTreeSet<String>> {
        self.features
            .into_iter()
            .map(|(name, features)| (name.to_owned(), features))
            .collect()
    }

    /// Records that `part` is on and makes it the cause of what follows. The
    /// cause before it comes back, for the caller to restore.
    fn follow(&mut self, crate_name: &str, feature: Option<&str>) -> Option<Enabled> {
        let part = Enabled {
            crate_name: crate_name.to_owned(),
            feature: feature.map(str::to_owned),
        };
        self.causes.insert(part.clone(), self.cause.clone());
        self.cause.replace(part)
    }

    /// The tables of `name` that build.
    fn tables(&self, name: &'a str) -> Vec<(Table, &'a BTreeMap<String, CargoDependencyInfo>)> {
        let manifest = &self.workspace.members[name];
        let mut tables = vec![(Table::Normal, &manifest.dependencies)];
        if self.build {
            tables.push((Table::Build, &manifest.build_dependencies));
        }
        if self.dev.contains(name) {
            tables.push((Table::Dev, &manifest.dev_dependencies));
        }
        tables
    }

    fn compile(&mut self, name: &'a str) -> Result<(), CargoWorkspaceError> {
        if self.features.contains_key(name) {
            return Ok(());
        }
        self.features.insert(name, BTreeSet::new());
        let cause = self.follow(name, None);
        for (table, dependencies) in self.tables(name) {
            for (key, dependency) in dependencies {
                if !dependency.optional {
                    self.link(name, table, key, dependency)?;
                }
            }
        }
        self.cause = cause;
        Ok(())
    }

    /// Turns the edge on: the crate it reaches builds with the edge's
    /// features, and the values waiting for the dependency apply.
    fn link(
        &mut self,
        name: &'a str,
        table: Table,
        key: &str,
        dependency: &'a CargoDependencyInfo,
    ) -> Result<(), CargoWorkspaceError> {
        if !self.linked.insert((name, table, key.to_owned())) {
            return Ok(());
        }
        self.on.insert((name, key.to_owned()));
        if let Some(target) = self.workspace.edge_target(dependency) {
            self.compile(target)?;
            if dependency.default_features {
                self.feature(target, "default")?;
            }
            for feature in &dependency.features {
                self.value(target, feature)?;
            }
        }
        let waiting = self.waiting.remove(&(name, key.to_owned())).unwrap_or_default();
        for Waiting { cause, feature } in waiting {
            let current = std::mem::replace(&mut self.cause, cause);
            self.forward(name, key, &feature)?;
            self.cause = current;
        }
        Ok(())
    }

    /// Turns the dependency `key` of `name` on in every table that builds.
    fn activate(&mut self, name: &'a str, key: &str) -> Result<(), CargoWorkspaceError> {
        let mut found = false;
        for (table, dependencies) in self.tables(name) {
            if let Some(dependency) = dependencies.get(key) {
                found = true;
                self.link(name, table, key, dependency)?;
            }
        }
        let manifest = &self.workspace.members[name];
        if found || manifest.build_dependencies.contains_key(key) || manifest.dev_dependencies.contains_key(key) {
            Ok(())
        } else {
            Err(CargoWorkspaceError::MissingDependency {
                crate_name: name.to_owned(),
                dependency: key.to_owned(),
            })
        }
    }

    fn feature(&mut self, name: &'a str, feature: &str) -> Result<(), CargoWorkspaceError> {
        let manifest = &self.workspace.members[name];
        if !has_feature(manifest, feature) {
            return if feature == "default" {
                Ok(())
            } else {
                Err(CargoWorkspaceError::MissingFeature {
                    crate_name: name.to_owned(),
                    feature: feature.to_owned(),
                })
            };
        }
        if (self.withheld)(feature) {
            return Ok(());
        }
        let enabled = self
            .features
            .get_mut(name)
            .expect("a crate's features turn on once it compiles");
        if !enabled.insert(feature.to_owned()) {
            return Ok(());
        }
        let cause = self.follow(name, Some(feature));
        match manifest.features.get(feature) {
            Some(values) => {
                for value in values {
                    self.value(name, value)?;
                }
            }
            None => self.activate(name, feature)?,
        }
        self.cause = cause;
        Ok(())
    }

    /// One entry of a feature's list or of an edge's `features`, read in
    /// `name`.
    fn value(&mut self, name: &'a str, value: &str) -> Result<(), CargoWorkspaceError> {
        if let Some(key) = value.strip_prefix("dep:") {
            return self.activate(name, key);
        }
        let Some((key, feature)) = value.split_once('/') else {
            return self.feature(name, value);
        };
        if let Some(key) = key.strip_suffix('?') {
            if self.on.contains(&(name, key.to_owned())) {
                return self.forward(name, key, feature);
            }
            self.waiting.entry((name, key.to_owned())).or_default().push(Waiting {
                cause: self.cause.clone(),
                feature: feature.to_owned(),
            });
            return Ok(());
        }
        // A strong `dependency/feature` turns the dependency on, and the
        // feature of its name when the crate has one.
        if has_feature(&self.workspace.members[name], key) {
            self.feature(name, key)?;
        }
        self.activate(name, key)?;
        self.forward(name, key, feature)
    }

    /// Turns `feature` on in the crate the dependency `key` of `name`
    /// reaches.
    fn forward(&mut self, name: &'a str, key: &str, feature: &str) -> Result<(), CargoWorkspaceError> {
        let mut targets = BTreeSet::new();
        for (table, dependencies) in self.tables(name) {
            if let Some(dependency) = dependencies.get(key)
                && self.linked.contains(&(name, table, key.to_owned()))
                && let Some(target) = self.workspace.edge_target(dependency)
            {
                targets.insert(target);
            }
        }
        for target in targets {
            self.value(target, feature)?;
        }
        Ok(())
    }

    /// One `--features` entry, applied to the selected crates it names.
    fn request(&mut self, selected: &[&'a str], requested: &str) -> Result<(), CargoWorkspaceError> {
        let Some((scope, feature)) = requested.split_once('/') else {
            let having = selected
                .iter()
                .copied()
                .filter(|name| has_feature(&self.workspace.members[*name], requested))
                .collect::<Vec<_>>();
            if having.is_empty() {
                return Err(CargoWorkspaceError::NoSelectedCrateWithFeature {
                    feature: requested.to_owned(),
                });
            }
            for name in having {
                self.feature(name, requested)?;
            }
            return Ok(());
        };
        if let Some(name) = selected.iter().copied().find(|name| *name == scope) {
            return self.feature(name, feature);
        }
        let key = scope.strip_suffix('?').unwrap_or(scope);
        let having = selected
            .iter()
            .copied()
            .filter(|name| {
                let manifest = &self.workspace.members[*name];
                [
                    &manifest.dependencies,
                    &manifest.build_dependencies,
                    &manifest.dev_dependencies,
                ]
                .into_iter()
                .any(|table| table.contains_key(key))
            })
            .collect::<Vec<_>>();
        if having.is_empty() {
            return Err(CargoWorkspaceError::NoSelectedCrateWithDependency {
                dependency: key.to_owned(),
            });
        }
        for name in having {
            self.value(name, requested)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/cargo_workspace/mod.rs"]
mod tests;
