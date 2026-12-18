//! The steps that check a change: those that build or test a member the
//! change touches, or a member that depends on one directly, and those that
//! build a C# project holding a changed path. A changed Cargo manifest or
//! lockfile also selects the workspace policy tests, which read the
//! dependency graph of every crate.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
};

use acacia_dev_support::{WorkspaceMetadataError, WorkspaceRootError};
use cargo_metadata::{DependencyKind, Metadata};

use crate::{
    cargo_selection::CargoSelectionError,
    package_steps::{RequestError, request},
    step_catalog::{CatalogStep, StepCatalogError, catalog_steps},
};

pub mod managed;

#[derive(Debug)]
pub enum CoveringError {
    StepCommand {
        step_id: String,
        source: CargoSelectionError,
    },
    StepManifestPathWithoutPackage {
        step_id: String,
    },
    MemberOutsideRoot {
        manifest: PathBuf,
        root: PathBuf,
    },
    ParsePaths(serde_json::Error),
    WorkspaceRoot(WorkspaceRootError),
    WorkspaceMetadata(WorkspaceMetadataError),
    Catalog(Box<StepCatalogError>),
    ManagedProject(managed::ManagedProjectError),
}

impl fmt::Display for CoveringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StepCommand { step_id, source } => {
                write!(f, "step `{step_id}`: read its cargo command: {source}")
            }
            Self::StepManifestPathWithoutPackage { step_id } => {
                write!(
                    f,
                    "step `{step_id}`: read its cargo command: the rule reads `-p`, not `--manifest-path`"
                )
            }
            Self::MemberOutsideRoot { manifest, root } => {
                write!(f, "{} lies outside {}", manifest.display(), root.display())
            }
            Self::ParsePaths(error) => write!(f, "covering takes a JSON array of paths: {error}"),
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::Catalog(error) => error.fmt(f),
            Self::ManagedProject(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CoveringError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::StepCommand { source, .. } => Some(source),
            Self::ParsePaths(error) => Some(error),
            Self::WorkspaceRoot(error) => Some(error),
            Self::WorkspaceMetadata(error) => Some(error),
            Self::Catalog(error) => Some(error.as_ref()),
            Self::ManagedProject(error) => Some(error),
            Self::StepManifestPathWithoutPackage { .. } | Self::MemberOutsideRoot { .. } => None,
        }
    }
}

impl From<WorkspaceRootError> for CoveringError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

impl From<WorkspaceMetadataError> for CoveringError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}

impl From<StepCatalogError> for CoveringError {
    fn from(error: StepCatalogError) -> Self {
        Self::Catalog(Box::new(error))
    }
}

impl From<managed::ManagedProjectError> for CoveringError {
    fn from(error: managed::ManagedProjectError) -> Self {
        Self::ManagedProject(error)
    }
}

/// The workspace members a step builds or tests.
#[derive(Debug, Eq, PartialEq)]
pub enum Reach {
    /// Every member: a cargo command with `--workspace`, or without `-p`.
    Workspace,
    /// These members, none for a step that runs no cargo command; `tests`
    /// says whether it compiles their tests, and with them their
    /// dev-dependencies.
    Members { packages: BTreeSet<String>, tests: bool },
}

/// The member the `prove` recipe builds and runs, with `cargo run -p`.
const PROVE_RUNNER: &str = "acacia-dev-check";

/// What `step` builds or tests: the packages its cargo command selects. A
/// feature-coverage row runs `cargo hack check --no-dev-deps`, so its
/// package is its id's, `feature-coverage.<package>.<target>.<lane>`:
/// package names hold no dot. A `just prove` step runs acacia-dev-check's
/// code, not its tests.
pub fn reach(step: &CatalogStep) -> Result<Reach, CoveringError> {
    if matches!(step.command.as_slice(), [program, recipe, ..] if program == "just" && recipe == "prove") {
        return Ok(Reach::Members {
            packages: BTreeSet::from([PROVE_RUNNER.to_owned()]),
            tests: false,
        });
    }
    match request(&step.command) {
        Some(Ok(request)) if request.workspace => Ok(Reach::Workspace),
        Some(Ok(request)) => Ok(Reach::Members {
            packages: request.selected.into_iter().collect(),
            tests: request.dev_dependencies,
        }),
        Some(Err(RequestError::Selection(source))) => Err(CoveringError::StepCommand {
            step_id: step.id.clone(),
            source,
        }),
        Some(Err(RequestError::ManifestPathWithoutPackage)) => Err(CoveringError::StepManifestPathWithoutPackage {
            step_id: step.id.clone(),
        }),
        None => Ok(Reach::Members {
            packages: step
                .id
                .strip_prefix("feature-coverage.")
                .and_then(|rest| rest.split('.').next())
                .map(str::to_owned)
                .into_iter()
                .collect(),
            tests: false,
        }),
    }
}

/// Each member's folder, relative to the workspace root, with its name.
pub fn members(root: &Path, metadata: &Metadata) -> Result<Vec<(PathBuf, String)>, CoveringError> {
    metadata
        .workspace_packages()
        .into_iter()
        .map(|package| {
            let folder = package
                .manifest_path
                .parent()
                .and_then(|folder| folder.as_std_path().strip_prefix(root).ok())
                .ok_or_else(|| CoveringError::MemberOutsideRoot {
                    manifest: package.manifest_path.as_std_path().to_path_buf(),
                    root: root.to_path_buf(),
                })?;
            Ok((folder.to_path_buf(), package.name.to_string()))
        })
        .collect()
}

/// What of a member uses a member it depends on.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Use {
    /// Only its tests, benches and examples: a dev-dependency.
    Tests,
    /// Its own code: a normal or build dependency.
    Code,
}

/// The members that depend directly on each member, with what of them uses
/// it.
pub fn dependents(metadata: &Metadata) -> BTreeMap<String, BTreeMap<String, Use>> {
    let names = metadata
        .workspace_packages()
        .into_iter()
        .map(|package| package.name.as_str())
        .collect::<BTreeSet<_>>();
    let mut dependents = BTreeMap::<String, BTreeMap<String, Use>>::new();
    for package in metadata.workspace_packages() {
        for dependency in &package.dependencies {
            if dependency.path.is_none()
                || dependency.name == package.name.as_str()
                || !names.contains(dependency.name.as_str())
            {
                continue;
            }
            let using = if dependency.kind == DependencyKind::Development {
                Use::Tests
            } else {
                Use::Code
            };
            let entry = dependents
                .entry(dependency.name.clone())
                .or_default()
                .entry(package.name.to_string())
                .or_insert(using);
            *entry = (*entry).max(using);
        }
    }
    dependents
}

/// The member whose folder holds `path`, the innermost one where members
/// nest.
pub fn owner<'a>(members: &'a [(PathBuf, String)], path: &Path) -> Option<&'a str> {
    members
        .iter()
        .filter(|(folder, _)| path.starts_with(folder))
        .max_by_key(|(folder, _)| folder.components().count())
        .map(|(_, name)| name.as_str())
}

/// The step that tests the workspace's dependency policy.
const POLICY_STEP: &str = "fast.dev-tests-policy";

fn is_cargo_manifest_or_lock(path: &str) -> bool {
    matches!(
        Path::new(path).file_name().and_then(|name| name.to_str()),
        Some("Cargo.toml" | "Cargo.lock")
    )
}

/// The steps that check a change to `paths`, and the paths they leave to be
/// checked by hand.
#[derive(Debug, Eq, PartialEq)]
pub struct Covering {
    /// Step ids, in catalog order.
    pub steps: Vec<String>,
    /// The paths no member and no C# project holds.
    pub unowned: Vec<String>,
    /// The paths held by C# projects, none of which a step builds.
    pub unbuilt: Vec<String>,
}

/// The steps among `steps` that build or test a member holding one of
/// `paths`, or the whole workspace; that build a member whose code depends
/// on one directly; that test a member whose tests do; or that build a C#
/// project among `projects` holding one of `paths`; and the policy tests when
/// any of `paths` is a `Cargo.toml` or `Cargo.lock`.
pub fn covering(
    steps: &[CatalogStep],
    members: &[(PathBuf, String)],
    dependents: &BTreeMap<String, BTreeMap<String, Use>>,
    projects: &[managed::Project],
    paths: &[String],
) -> Result<Covering, CoveringError> {
    let mut changed = BTreeSet::new();
    let mut held = Vec::new();
    let mut unowned = Vec::new();
    for path in paths {
        let member = owner(members, Path::new(path));
        let holders = managed::holders(projects, path);
        if let Some(name) = member {
            changed.insert(name);
        } else if holders.is_empty() {
            unowned.push(path.clone());
        }
        if !holders.is_empty() {
            held.push((path, holders));
        }
    }
    let changed_projects = held
        .iter()
        .flat_map(|(_, holders)| holders.iter().copied())
        .collect::<BTreeSet<_>>();
    let by_id = steps
        .iter()
        .map(|step| (step.id.as_str(), step))
        .collect::<BTreeMap<_, _>>();
    let mut built = BTreeSet::new();
    // Each member the change reaches, with the least of it a step must
    // compile to check the change.
    let mut reached = BTreeMap::<&str, Use>::new();
    for name in &changed {
        for (dependent, using) in dependents.get(*name).into_iter().flatten() {
            let entry = reached.entry(dependent.as_str()).or_insert(*using);
            *entry = (*entry).max(*using);
        }
    }
    for name in &changed {
        reached.insert(name, Use::Code);
    }
    let dependency_change = paths.iter().any(|path| is_cargo_manifest_or_lock(path));
    let mut ids = Vec::new();
    for step in steps {
        let builds = managed::reach(step, &by_id, projects);
        let covers = match reach(step)? {
            Reach::Workspace => !changed.is_empty(),
            Reach::Members { packages, tests } => packages.iter().any(|name| match reached.get(name.as_str()) {
                Some(Use::Code) => true,
                Some(Use::Tests) => tests,
                None => false,
            }),
        } || !builds.is_disjoint(&changed_projects)
            || (dependency_change && step.id == POLICY_STEP);
        if covers {
            ids.push(step.id.clone());
        }
        built.extend(builds);
    }
    let unbuilt = held
        .into_iter()
        .filter(|(_, holders)| holders.is_disjoint(&built))
        .map(|(path, _)| path.clone())
        .collect();
    Ok(Covering {
        steps: ids,
        unowned,
        unbuilt,
    })
}

/// `acacia-dev-catalog covering <paths>`: `paths` is a JSON array of paths
/// relative to the workspace root. Prints the id of each step that checks a
/// change to them, one per line in catalog order, and names on stderr each
/// path no member or C# project holds and each whose C# projects no step
/// builds.
pub fn print(paths: &str) -> Result<(), CoveringError> {
    let paths = serde_json::from_str::<Vec<String>>(paths).map_err(CoveringError::ParsePaths)?;
    let root = acacia_dev_support::workspace_root()?;
    let metadata = acacia_dev_support::workspace_metadata(&root)?;
    let members = members(&root, &metadata)?;
    let covering = covering(
        &catalog_steps(&root)?,
        &members,
        &dependents(&metadata),
        &managed::projects(&root, &members)?,
        &paths,
    )?;
    for path in &covering.unowned {
        eprintln!("covering: no workspace member or C# project holds {path}; choose the steps that check it by hand");
    }
    for path in &covering.unbuilt {
        eprintln!("covering: no step builds the C# project that holds {path}; choose the steps that check it by hand");
    }
    for id in &covering.steps {
        println!("{id}");
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/covering/mod.rs"]
mod tests;
