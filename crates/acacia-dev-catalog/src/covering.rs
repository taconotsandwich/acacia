//! The steps that check a change: those that build or test a member the
//! change touches, or a member that depends on one directly.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use cargo_metadata::{DependencyKind, Metadata};

use crate::{
    package_steps::request,
    step_catalog::{CatalogStep, catalog_steps},
};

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
pub fn reach(step: &CatalogStep) -> Result<Reach, String> {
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
        Some(Err(error)) => Err(format!("step `{}`: read its cargo command: {error}", step.id)),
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
pub fn members(root: &Path, metadata: &Metadata) -> Result<Vec<(PathBuf, String)>, String> {
    metadata
        .workspace_packages()
        .into_iter()
        .map(|package| {
            let folder = package
                .manifest_path
                .parent()
                .and_then(|folder| folder.as_std_path().strip_prefix(root).ok())
                .ok_or_else(|| format!("{} lies outside {}", package.manifest_path, root.display()))?;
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

/// The steps that check a change to `paths`, and the paths no member holds.
#[derive(Debug, Eq, PartialEq)]
pub struct Covering {
    /// Step ids, in catalog order.
    pub steps: Vec<String>,
    pub unowned: Vec<String>,
}

/// The steps among `steps` that build or test a member holding one of
/// `paths`, or the whole workspace; that build a member whose code depends
/// on one directly; or that test a member whose tests do.
pub fn covering(
    steps: &[CatalogStep],
    members: &[(PathBuf, String)],
    dependents: &BTreeMap<String, BTreeMap<String, Use>>,
    paths: &[String],
) -> Result<Covering, String> {
    let mut changed = BTreeSet::new();
    let mut unowned = Vec::new();
    for path in paths {
        match owner(members, Path::new(path)) {
            Some(name) => {
                changed.insert(name);
            }
            None => unowned.push(path.clone()),
        }
    }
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
    let mut ids = Vec::new();
    for step in steps {
        let covers = match reach(step)? {
            Reach::Workspace => !changed.is_empty(),
            Reach::Members { packages, tests } => packages.iter().any(|name| match reached.get(name.as_str()) {
                Some(Use::Code) => true,
                Some(Use::Tests) => tests,
                None => false,
            }),
        };
        if covers {
            ids.push(step.id.clone());
        }
    }
    Ok(Covering { steps: ids, unowned })
}

/// `acacia-dev-catalog covering <paths>`: `paths` is a JSON array of paths
/// relative to the workspace root. Prints the id of each step that checks a
/// change to them, one per line in catalog order, and names each path no
/// member holds on stderr.
pub fn print(paths: &str) -> Result<(), String> {
    let paths = serde_json::from_str::<Vec<String>>(paths)
        .map_err(|error| format!("covering takes a JSON array of paths: {error}"))?;
    let root = acacia_dev_support::workspace_root()?;
    let metadata = acacia_dev_support::workspace_metadata(&root)?;
    let covering = covering(
        &catalog_steps(&root)?,
        &members(&root, &metadata)?,
        &dependents(&metadata),
        &paths,
    )?;
    for path in &covering.unowned {
        eprintln!("covering: no workspace member holds {path}; choose the steps that check it by hand");
    }
    for id in &covering.steps {
        println!("{id}");
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/covering/mod.rs"]
mod tests;
