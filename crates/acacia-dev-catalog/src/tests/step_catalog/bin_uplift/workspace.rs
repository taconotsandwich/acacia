//! The workspace as one program: every member target's items, read from the
//! root file Cargo metadata names for it, and the member libraries each target
//! can name. Build scripts run while Cargo builds, never under a step's tests,
//! so only the variables they watch are kept.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use cargo_metadata::{DependencyKind, TargetKind};

use super::program::{Crate, Program};
use super::source;
use crate::cargo_inventory::CargoInventory;

#[path = "workspace_cache.rs"]
mod cache_tests;

pub(super) struct Workspace {
    pub(super) program: Program,
    /// Each member bin's package, by bin name.
    pub(super) bins: BTreeMap<String, String>,
    /// Each member package, by name.
    pub(super) members: BTreeMap<String, Member>,
    /// The variables whose value Cargo builds into a member: those a build
    /// script watches and those `env!` or `option_env!` reads.
    pub(super) watched: BTreeSet<String>,
}

pub(super) const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct ExternalDependency {
    pub(super) package: String,
    pub(super) registry: bool,
}

impl ExternalDependency {
    pub(super) fn from_metadata(package: &str, source: Option<&str>, locked: bool) -> Self {
        Self {
            package: package.to_owned(),
            registry: source == Some(CRATES_IO) && locked,
        }
    }
}

/// A member package: its manifest, relative to the root, its bins, and the
/// one `cargo run` picks when it names none.
#[derive(Debug, Default)]
pub(super) struct Member {
    pub(super) manifest: String,
    pub(super) bins: Vec<String>,
    pub(super) default_run: Option<String>,
    pub(super) build_script: bool,
    pub(super) feature_absence: bool,
}

fn library(kinds: &[TargetKind]) -> bool {
    kinds.iter().any(|kind| {
        matches!(
            kind,
            TargetKind::Lib
                | TargetKind::RLib
                | TargetKind::DyLib
                | TargetKind::CDyLib
                | TargetKind::StaticLib
                | TargetKind::ProcMacro
        )
    })
}

/// Each file's items, parsed on every core: the workspace's sources take
/// most of the guard's time.
fn units(files: &[&Path]) -> Result<Vec<Arc<source::Unit>>, String> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let chunk = files.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let workers = files
            .chunks(chunk)
            .map(|files| {
                scope.spawn(move || {
                    files
                        .iter()
                        .map(|file| source::unit(file).map(Arc::new))
                        .collect::<Result<Vec<_>, _>>()
                })
            })
            .collect::<Vec<_>>();
        let mut units = Vec::new();
        for worker in workers {
            units.extend(
                worker
                    .join()
                    .map_err(|_| "a parsing thread panicked".to_owned())??,
            );
        }
        Ok(units)
    })
}

fn workspace_units(root: &Path, files: &[&Path]) -> Result<Vec<Arc<source::Unit>>, String> {
    // Like CargoInventory, live analyses read one immutable workspace snapshot.
    // Fixture roots stay uncached so edits remain visible to subsequent loads.
    if acacia_dev_support::workspace_root().is_ok_and(|workspace| workspace == root) {
        static UNITS: OnceLock<Result<Vec<Arc<source::Unit>>, String>> = OnceLock::new();
        UNITS.get_or_init(|| units(files)).clone()
    } else {
        units(files)
    }
}

impl Workspace {
    pub(super) fn load(root: &Path) -> Result<Workspace, String> {
        let packages = CargoInventory::workspace_members(root)?;
        let locked = locked_packages(root)?;
        let incoming = packages
            .iter()
            .flat_map(|owner| {
                owner
                    .dependencies
                    .iter()
                    .map(|dependency| dependency.name.as_str())
            })
            .collect::<BTreeSet<_>>();
        let sources_known = packages
            .iter()
            .flat_map(|package| &package.dependencies)
            .all(|dependency| {
                packages.iter().any(|package| {
                    package.name.as_str() == dependency.name
                        && dependency.source.is_none()
                        && dependency.path.as_deref() == package.manifest_path.parent()
                }) || (dependency
                    .source
                    .as_ref()
                    .map(ToString::to_string)
                    .as_deref()
                    == Some(CRATES_IO)
                    && locked.registry.contains(&dependency.name))
            });
        let mut members = BTreeMap::new();
        // Each member library: its crate's index and the identifier its
        // dependents name it by when they do not rename it.
        let mut libraries = BTreeMap::new();
        let mut targets = Vec::new();
        let mut scripts = Vec::new();
        for package in &packages {
            let member = members
                .entry(package.name.to_string())
                .or_insert_with(|| Member {
                    manifest: package
                        .manifest_path
                        .as_std_path()
                        .strip_prefix(root)
                        .map_or_else(
                            |_| package.manifest_path.to_string(),
                            |path| path.to_string_lossy().into_owned(),
                        ),
                    bins: Vec::new(),
                    default_run: package.default_run.clone(),
                    build_script: package
                        .targets
                        .iter()
                        .any(|target| target.kind.contains(&TargetKind::CustomBuild)),
                    feature_absence: sources_known
                        && locked.unique.contains(package.name.as_str())
                        && !incoming.contains(package.name.as_str())
                        && !locked.incoming.contains(package.name.as_str()),
                });
            for target in &package.targets {
                if target.kind.contains(&TargetKind::CustomBuild) {
                    scripts.push(target.src_path.as_std_path());
                    continue;
                }
                if target.kind.contains(&TargetKind::Bin) {
                    member.bins.push(target.name.clone());
                }
                if library(&target.kind) {
                    libraries.insert(
                        package.name.to_string(),
                        (targets.len(), target.name.replace('-', "_")),
                    );
                }
                targets.push((package, target));
            }
        }
        let files = targets
            .iter()
            .map(|(_, target)| target.src_path.as_std_path())
            .chain(scripts.iter().copied())
            .collect::<Vec<_>>();
        let mut parsed = workspace_units(root, &files)?;
        let script_units = parsed.split_off(targets.len());
        for (file, unit) in scripts.iter().zip(&script_units) {
            let Some(package) = packages.iter().find(|package| {
                package.targets.iter().any(|target| {
                    target.kind.contains(&TargetKind::CustomBuild)
                        && target.src_path.as_std_path() == *file
                })
            }) else {
                continue;
            };
            let one_script = package
                .targets
                .iter()
                .filter(|target| target.kind.contains(&TargetKind::CustomBuild))
                .count()
                == 1;
            let no_build_dependencies = !package
                .dependencies
                .iter()
                .any(|dependency| dependency.kind == DependencyKind::Build);
            if one_script
                && no_build_dependencies
                && unit.feature_neutral_build_script == Some(true)
            {
                members.get_mut(package.name.as_str()).unwrap().build_script = false;
            }
        }
        let mut crates = targets
            .iter()
            .zip(parsed)
            .map(|((package, target), unit)| {
                let mut kinds = target
                    .kind
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>();
                kinds.sort();
                kinds.dedup();
                Crate {
                    package: package.name.to_string(),
                    target: target.name.clone(),
                    kind: kinds.join("+"),
                    unit,
                    deps: BTreeMap::new(),
                    external_dependencies: BTreeMap::new(),
                    normal: BTreeSet::new(),
                }
            })
            .collect::<Vec<_>>();
        for package in &packages {
            let own = libraries.get(package.name.as_str());
            for (index, krate) in crates
                .iter_mut()
                .enumerate()
                .filter(|(_, krate)| krate.package == package.name.as_str())
            {
                if let Some((at, ident)) = own.filter(|(at, _)| *at != index) {
                    krate.deps.insert(ident.clone(), *at);
                    krate.normal.insert(*at);
                }
                // Every target's `#[cfg(test)]` code names the development
                // dependencies, and its test binary links them.
                for dependency in &package.dependencies {
                    let normal = match dependency.kind {
                        DependencyKind::Normal => true,
                        DependencyKind::Development => false,
                        _ => continue,
                    };
                    let Some((at, ident)) = libraries.get(&dependency.name) else {
                        let name = dependency
                            .rename
                            .as_deref()
                            .unwrap_or(&dependency.name)
                            .replace('-', "_");
                        let source = dependency.source.as_ref().map(ToString::to_string);
                        krate.external_dependencies.entry(name).or_default().insert(
                            ExternalDependency::from_metadata(
                                &dependency.name,
                                source.as_deref(),
                                locked.registry.contains(&dependency.name),
                            ),
                        );
                        continue;
                    };
                    let ident = dependency
                        .rename
                        .as_ref()
                        .map_or_else(|| ident.clone(), |name| name.replace('-', "_"));
                    krate.deps.insert(ident, *at);
                    if normal {
                        krate.normal.insert(*at);
                    }
                }
            }
        }
        let scripts = scripts
            .iter()
            .map(|script| script.display().to_string())
            .zip(script_units)
            .collect::<Vec<_>>();
        let mut workspace = Workspace::new(crates, members, &scripts)?;
        for package in &packages {
            let aliases = package
                .dependencies
                .iter()
                .map(|dependency| dependency.rename.as_deref().unwrap_or(&dependency.name))
                .collect::<BTreeSet<_>>();
            for alias in aliases {
                let mut declarations = package.dependencies.iter().filter(|dependency| {
                    dependency.rename.as_deref().unwrap_or(&dependency.name) == alias
                });
                if !declarations.all(|dependency| dependency.optional) {
                    continue;
                }
                let dep = format!("dep:{alias}");
                let feature_prefix = format!("{alias}/");
                let activators = package
                    .features
                    .iter()
                    .filter(|(_, members)| {
                        members
                            .iter()
                            .any(|member| member == &dep || member.starts_with(&feature_prefix))
                    })
                    .map(|(feature, _)| feature.clone())
                    .collect::<BTreeSet<_>>();
                if !activators.is_empty() {
                    workspace.program.optional_dependencies.insert(
                        (package.name.to_string(), alias.replace('-', "_")),
                        activators,
                    );
                }
            }
        }
        Ok(workspace)
    }

    /// The workspace of `crates`, the targets of `members`, whose build
    /// scripts are `scripts`, each with the name its errors carry.
    pub(super) fn new(
        crates: Vec<Crate>,
        mut members: BTreeMap<String, Member>,
        scripts: &[(String, Arc<source::Unit>)],
    ) -> Result<Workspace, String> {
        // Compiler links include the root's own bin-to-lib edge. Only
        // another package can add incoming dependency feature unification.
        for compiled in &crates {
            for dependency in compiled.deps.values().map(|index| &crates[*index]) {
                if dependency.package != compiled.package
                    && let Some(member) = members.get_mut(&dependency.package)
                {
                    member.feature_absence = false;
                }
            }
        }
        let bins = members
            .iter()
            .flat_map(|(package, member)| {
                member
                    .bins
                    .iter()
                    .map(move |bin| (bin.clone(), package.clone()))
            })
            .collect();
        let mut watched = BTreeSet::new();
        for (script, unit) in scripts {
            watched.extend(rerun_variables(unit).map_err(|error| format!("{script}: {error}"))?);
        }
        let units = crates
            .iter()
            .map(|krate| &krate.unit)
            .chain(scripts.iter().map(|(_, unit)| unit));
        for unit in units {
            for item in &unit.items {
                for names in item.names.selected(&[], &BTreeSet::new(), None) {
                    watched.extend(names.envs.iter().cloned());
                }
            }
        }
        Ok(Workspace {
            program: Program::new(crates),
            bins,
            members,
            watched,
        })
    }
}

/// The variables a build script tells Cargo to rerun it for: each
/// `cargo:rerun-if-env-changed=NAME` literal, with a `{NAME}` argument read
/// from the string constant it names.
fn rerun_variables(unit: &source::Unit) -> Result<BTreeSet<String>, String> {
    let selected = unit
        .items
        .iter()
        .flat_map(|item| item.names.selected(&[], &BTreeSet::new(), None))
        .collect::<Vec<_>>();
    let constant = |name: &str| {
        unit.items
            .iter()
            .filter(|item| item.kind == source::Kind::Value && item.name == name)
            .find_map(|item| item.names.literals.first().cloned())
            .or_else(|| {
                selected
                    .iter()
                    .find_map(|names| names.consts.get(name).cloned())
            })
    };
    let mut found = BTreeSet::new();
    for literal in selected.iter().flat_map(|names| &names.literals) {
        let Some(variable) = literal
            .strip_prefix("cargo::rerun-if-env-changed=")
            .or_else(|| literal.strip_prefix("cargo:rerun-if-env-changed="))
        else {
            continue;
        };
        if !variable.contains(['{', '}']) {
            found.insert(variable.to_owned());
            continue;
        }
        let resolved = variable
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
            .and_then(constant)
            .ok_or_else(|| format!("cannot read the variable `{literal}` watches"))?;
        found.insert(resolved);
    }
    Ok(found)
}

/// Lockfile identity facts, not dependency resolution: every locked package
/// with a name must be the checksummed crates.io package before an API can be
/// trusted by name. Any missing, local, Git or ambiguous identity stays unknown.
#[derive(Default)]
struct LockedPackages {
    registry: BTreeSet<String>,
    unique: BTreeSet<String>,
    incoming: BTreeSet<String>,
}

fn locked_packages(root: &Path) -> Result<LockedPackages, String> {
    let text = match std::fs::read_to_string(root.join("Cargo.lock")) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LockedPackages::default());
        }
        Err(error) => return Err(format!("read Cargo.lock for API ownership: {error}")),
    };
    let lock: toml::Value = toml::from_str(&text)
        .map_err(|error| format!("parse Cargo.lock for API ownership: {error}"))?;
    let packages = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "Cargo.lock has no package inventory".to_owned())?;
    let mut names = BTreeMap::<String, bool>::new();
    let mut counts = BTreeMap::<String, usize>::new();
    let mut incoming = BTreeSet::new();
    for package in packages {
        let Some(name) = package.get("name").and_then(toml::Value::as_str) else {
            return Err("Cargo.lock package has no name".to_owned());
        };
        *counts.entry(name.to_owned()).or_default() += 1;
        if let Some(dependencies) = package.get("dependencies") {
            let dependencies = dependencies
                .as_array()
                .ok_or("Cargo.lock dependencies are not an array")?;
            for dependency in dependencies {
                let dependency = dependency
                    .as_str()
                    .and_then(|value| value.split_whitespace().next())
                    .ok_or("Cargo.lock dependency has no package name")?;
                incoming.insert(dependency.to_owned());
            }
        }
        let registry = package.get("source").and_then(toml::Value::as_str) == Some(CRATES_IO);
        let checksum = package
            .get("checksum")
            .and_then(toml::Value::as_str)
            .is_some_and(|value| {
                value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
        *names.entry(name.to_owned()).or_insert(true) &= registry && checksum;
    }
    Ok(LockedPackages {
        registry: names
            .into_iter()
            .filter_map(|(name, canonical)| canonical.then_some(name))
            .collect(),
        unique: counts
            .into_iter()
            .filter_map(|(name, count)| (count == 1).then_some(name))
            .collect(),
        incoming,
    })
}
