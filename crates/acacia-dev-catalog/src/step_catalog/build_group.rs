//! The build group of a cargo test step: everything that decides the test
//! executables it builds. Steps of one group build exactly the same ones, so
//! the step runner runs them side by side and, when asked, removes those
//! executables once the last of them has ended; and likewise a build folder
//! only some steps use, once the last of them has ended.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use serde::Serialize;

#[path = "build_group/published_readers.rs"]
mod published_readers;

use crate::cargo_inventory::{CargoInventory, InventoryPackage};
use crate::cargo_selection::{
    CargoCommandSelection, CargoSelectionCommand, CargoTargetSelector, cargo_command_selection, enabled_features,
};

use super::{
    CatalogStep, EnvValue,
    build_folder::{claimable, consumed_folders, exclusive_folders, fixture_folder},
    cargo_test::{cargo_test, cargo_tests},
    catalog_steps,
};

/// A step's build group and build folder, as the step runner reads them from
/// `acacia-dev-catalog build-groups`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct StepGroup {
    pub id: String,
    pub group: Option<String>,
    /// Build groups whose published executables this step reopens.
    pub reads: Vec<String>,
    /// The command that lists the test executables the step builds, as
    /// cargo's JSON messages, and runs none of them; `None` for a step that
    /// runs only doctests, which leave no executable.
    pub list: Option<Vec<String>>,
    /// The folders it reads or writes, each as an absolute path. Every user
    /// of a folder belongs to that folder's group.
    pub folders: Vec<String>,
    /// Rewritten command words when an engine profile narrows the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    /// Rewritten body lines to run directly instead of the recipe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<Vec<String>>>,
    /// Resolved environment attributes for a rewritten step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    /// Why an active engine profile leaves this step out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_reason: Option<String>,
}

/// Where a build leaves its test executables: two builds alike in all of it
/// write the same files, whatever else tells them apart.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Place {
    package: String,
    features: BTreeSet<String>,
    /// `None` for cargo's default, the host.
    target: Option<String>,
    /// `None` for the default `target`.
    target_dir: Option<String>,
    /// The profile's output folder, `None` for `debug`.
    profile_dir: Option<String>,
}

struct Build {
    place: Place,
    key: String,
    list: Option<Vec<String>>,
    /// The target folder it picks for itself, relative to the workspace.
    own_dir: Option<String>,
}

/// How a variable in a step's environment bears on what cargo builds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Bearing {
    /// It picks the target triple, and so the folder the executables land in.
    Target,
    /// It picks the target folder.
    TargetDir,
    /// It changes what the executables hold, not where they land.
    Content,
    /// Another cargo or toolchain variable, which can move or change the
    /// executables in ways the group does not model.
    Unmodeled,
    /// It reaches only what runs.
    Runtime,
}

fn bearing(name: &str) -> Bearing {
    match name {
        "CARGO_BUILD_TARGET" => Bearing::Target,
        "CARGO_TARGET_DIR" => Bearing::TargetDir,
        "CARGO_INCREMENTAL" => Bearing::Content,
        _ if name.starts_with("CARGO_PROFILE_") || name.ends_with("RUSTFLAGS") || name.ends_with("RUSTDOCFLAGS") => {
            Bearing::Content
        }
        _ if name.starts_with("CARGO_") || name.starts_with("RUSTC") || name.starts_with("RUSTUP_") => {
            Bearing::Unmodeled
        }
        _ => Bearing::Runtime,
    }
}

/// The build group and build folder of each step that has one, in catalog
/// order. `ambient` reads the step runner's environment, which every step
/// inherits unless it sets or unsets a variable, so a group names only what
/// its steps change. A cargo test step has no group when its command or
/// environment does not show what it builds, and neither has any step whose
/// executables land where those of a step with another group do. A step has
/// a folder when it runs a fixture command, or picks a target folder under
/// `target/acacia-dev` for its cargo test build, and no other step names
/// that folder.
pub fn build_groups(
    root: &Path,
    inventory: &CargoInventory,
    steps: &[CatalogStep],
    ambient: &dyn Fn(&str) -> Option<String>,
) -> Vec<StepGroup> {
    let active = steps
        .iter()
        .filter(|step| step.left_out_reason.is_none())
        .cloned()
        .collect::<Vec<_>>();
    let mut builds = active
        .iter()
        .filter_map(|step| Some((step.id.as_str(), build(root, inventory, step, ambient)?)))
        .collect::<BTreeMap<_, _>>();
    let mut keys = BTreeMap::<&Place, BTreeSet<&str>>::new();
    for build in builds.values() {
        keys.entry(&build.place).or_default().insert(&build.key);
    }
    let shared = keys
        .into_iter()
        .filter(|(_, keys)| keys.len() > 1)
        .map(|(place, _)| place.clone())
        .collect::<BTreeSet<_>>();
    let readers = published_readers::readers(root, &active, &builds, &shared);
    let users = active
        .iter()
        .filter_map(|step| {
            let id = step.id.as_str();
            let folder = fixture_folder(step)
                .map(str::to_owned)
                .or_else(|| builds.get(id)?.own_dir.clone().filter(|folder| claimable(folder)))?;
            Some((id, folder))
        })
        .collect();
    let private = exclusive_folders(root, &active, users);
    let mut folders = consumed_folders(root, &active);
    for (id, reader) in &readers {
        folders.entry(*id).or_default().extend(reader.folders.clone());
    }
    for (id, folder) in private {
        folders.entry(id).or_default().insert(folder);
    }
    steps
        .iter()
        .filter_map(|step| {
            if let Some(reason) = &step.left_out_reason {
                return Some(StepGroup {
                    id: step.id.clone(),
                    group: None,
                    reads: Vec::new(),
                    list: None,
                    folders: Vec::new(),
                    command: None,
                    lines: None,
                    env: None,
                    profile_reason: Some(reason.clone()),
                });
            }
            let build = builds
                .remove(step.id.as_str())
                .filter(|build| !shared.contains(&build.place));
            let folders = folders
                .get(step.id.as_str())
                .into_iter()
                .flatten()
                .map(|folder| root.join(folder).display().to_string())
                .collect::<Vec<_>>();
            let reads = readers
                .get(step.id.as_str())
                .map(|reader| reader.groups.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            (build.is_some() || !folders.is_empty() || !reads.is_empty() || step.rewritten).then(|| {
                let (group, list) = build.map_or((None, None), |build| {
                    // Listing after folder removal would rebuild into the
                    // tree the folder worker just freed.
                    let removed_as_folder = build
                        .own_dir
                        .as_ref()
                        .is_some_and(|dir| folders.iter().any(|folder| root.join(dir).starts_with(folder)));
                    (Some(build.key), build.list.filter(|_| !removed_as_folder))
                });
                let (command, lines, env) = if step.rewritten {
                    (
                        Some(step.command.clone()),
                        Some(step.lines.clone()),
                        Some(resolved_env(root, step)),
                    )
                } else {
                    (None, None, None)
                };
                StepGroup {
                    id: step.id.clone(),
                    group,
                    reads,
                    list,
                    folders,
                    command,
                    lines,
                    env,
                    profile_reason: None,
                }
            })
        })
        .collect()
}

fn resolved_env(root: &Path, step: &CatalogStep) -> BTreeMap<String, String> {
    step.env
        .iter()
        .map(|(key, value)| {
            let value = match value {
                EnvValue::Literal(text) => text.clone(),
                EnvValue::Workspace(path) => root.join(path).display().to_string(),
            };
            (key.clone(), value)
        })
        .collect()
}

fn build(
    root: &Path,
    inventory: &CargoInventory,
    step: &CatalogStep,
    ambient: &dyn Fn(&str) -> Option<String>,
) -> Option<Build> {
    let test = cargo_test(inventory, step)?.ok()?;
    let names = step.env.keys().chain(&step.unset).collect::<BTreeSet<_>>();
    if names.iter().any(|name| bearing(name.as_str()) == Bearing::Unmodeled) {
        return None;
    }
    let args = step.args();
    let end = args.iter().position(|arg| *arg == "--").unwrap_or(args.len());
    let cargo = cargo_command_selection(CargoSelectionCommand::Test, &args[..end])
        .ok()?
        .cargo;
    let package = inventory.packages.get(&test.package)?;
    let features = enabled_features(&test.package, package, &cargo).ok()?;
    let value = |name: &str| step_value(root, step, name, ambient);

    let target = cargo.target.map(str::to_owned).or_else(|| value("CARGO_BUILD_TARGET"));
    let default_target = ambient("CARGO_BUILD_TARGET");
    let target_dir = folder(
        root,
        cargo
            .target_dir
            .map(str::to_owned)
            .or_else(|| value("CARGO_TARGET_DIR")),
    );
    let default_dir = folder(root, ambient("CARGO_TARGET_DIR"));
    let profile = match (cargo.release, cargo.profile) {
        (true, _) | (false, Some("release")) => Some("release"),
        (false, Some("dev")) | (false, None) => None,
        (false, Some(profile)) => Some(profile),
    };
    let place = Place {
        package: test.package.clone(),
        features: features.clone(),
        target: target.clone(),
        target_dir: target_dir.clone(),
        profile_dir: match profile {
            None | Some("test") => None,
            Some("release" | "bench") => Some("release".to_owned()),
            Some(profile) => Some(profile.to_owned()),
        },
    };

    let mut named = generators(&test.package, package, &features);
    named.extend(dependency_features(&test.package, &cargo));
    let mut key = format!("{}[{}]", test.package, named.into_iter().collect::<Vec<_>>().join(","));
    if target != default_target {
        key += &format!(" target={}", target.as_deref().unwrap_or("<host>"));
    }
    if target_dir != default_dir {
        key += &format!(" target-dir={}", target_dir.as_deref().unwrap_or("target"));
    }
    if let Some(profile) = profile {
        key += &format!(" profile={profile}");
    }
    for name in names.iter().filter(|name| bearing(name.as_str()) == Bearing::Content) {
        let own = value(name);
        if own != ambient(name) {
            key += &format!(" {name}={}", own.as_deref().unwrap_or("<unset>"));
        }
    }
    Some(Build {
        place,
        key,
        list: list_args(&cargo).map(|args| list_command(root, step, args)),
        own_dir: if target_dir == default_dir { None } else { target_dir },
    })
}

/// The value `name` has where the step's cargo runs: none when its command
/// unsets it, else its own, else the step runner's.
fn step_value(root: &Path, step: &CatalogStep, name: &str, ambient: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if step.unset.iter().any(|unset| unset == name) {
        return None;
    }
    match step.env.get(name) {
        Some(EnvValue::Literal(value)) => Some(value.clone()),
        Some(EnvValue::Workspace(path)) => Some(root.join(path).display().to_string()),
        None => ambient(name),
    }
}

/// A target folder relative to the workspace when it lies inside it, `None`
/// for the default `target`.
fn folder(root: &Path, dir: Option<String>) -> Option<String> {
    let dir = dir?;
    let path = Path::new(&dir);
    let relative = path.strip_prefix(root).unwrap_or(path);
    (relative != Path::new("target")).then(|| relative.display().to_string())
}

/// The enabled features that no other one implies without being implied by
/// it: they enable the rest, so they name the whole set in short.
fn generators(package_name: &str, package: &InventoryPackage, enabled: &BTreeSet<String>) -> BTreeSet<String> {
    let implied = enabled
        .iter()
        .map(|feature| {
            let alone = CargoCommandSelection {
                features: vec![feature.as_str()],
                no_default_features: true,
                ..CargoCommandSelection::default()
            };
            let closure = enabled_features(package_name, package, &alone).unwrap_or_default();
            (feature.as_str(), closure)
        })
        .collect::<BTreeMap<_, _>>();
    enabled
        .iter()
        .filter(|feature| {
            !implied.iter().any(|(other, closure)| {
                *other != feature.as_str() && closure.contains(*feature) && !implied[feature.as_str()].contains(*other)
            })
        })
        .cloned()
        .collect()
}

/// The features of other packages the command names, `dependency/feature`,
/// which change the dependencies the package's executables link.
fn dependency_features(package: &str, cargo: &CargoCommandSelection<'_>) -> BTreeSet<String> {
    cargo
        .features
        .iter()
        .flat_map(|raw| raw.split(|character: char| character == ',' || character.is_whitespace()))
        .filter(|feature| feature.split_once('/').is_some_and(|(scope, _)| scope != package))
        .map(str::to_owned)
        .collect()
}

/// Cargo's arguments to build what the command builds and run nothing, with
/// a JSON message for each artifact; `None` when it runs only doctests.
fn list_args(cargo: &CargoCommandSelection<'_>) -> Option<Vec<String>> {
    if cargo.targets == [CargoTargetSelector::Doc] {
        return None;
    }
    let mut args = vec!["test"];
    for &package in &cargo.packages {
        args.extend(["--package", package]);
    }
    for &features in &cargo.features {
        args.extend(["--features", features]);
    }
    if cargo.no_default_features {
        args.push("--no-default-features");
    }
    if cargo.all_features {
        args.push("--all-features");
    }
    for &target in &cargo.targets {
        match target {
            CargoTargetSelector::Lib => args.push("--lib"),
            CargoTargetSelector::Doc => {}
            CargoTargetSelector::Bins => args.push("--bins"),
            CargoTargetSelector::Tests => args.push("--tests"),
            CargoTargetSelector::Examples => args.push("--examples"),
            CargoTargetSelector::Benches => args.push("--benches"),
            CargoTargetSelector::AllTargets => args.push("--all-targets"),
            CargoTargetSelector::Bin(name) => args.extend(["--bin", name]),
            CargoTargetSelector::IntegrationTest(name) => args.extend(["--test", name]),
            CargoTargetSelector::Example(name) => args.extend(["--example", name]),
            CargoTargetSelector::Bench(name) => args.extend(["--bench", name]),
        }
    }
    if let Some(target) = cargo.target {
        args.extend(["--target", target]);
    }
    if let Some(target_dir) = cargo.target_dir {
        args.extend(["--target-dir", target_dir]);
    }
    if cargo.release {
        args.push("--release");
    }
    if let Some(profile) = cargo.profile {
        args.extend(["--profile", profile]);
    }
    args.extend(
        cargo
            .execution_flags
            .iter()
            .copied()
            .filter(|flag| matches!(*flag, "--locked" | "--offline" | "--frozen")),
    );
    args.extend(["--no-run", "--message-format=json-render-diagnostics"]);
    Some(args.into_iter().map(str::to_owned).collect())
}

/// `cargo` with `args`, under the variables of the step's environment that
/// bear on what it builds.
fn list_command(root: &Path, step: &CatalogStep, args: Vec<String>) -> Vec<String> {
    let mut command = Vec::new();
    for name in step.unset.iter().filter(|name| bearing(name) != Bearing::Runtime) {
        command.extend(["-u".to_owned(), name.clone()]);
    }
    for (name, value) in step.env.iter().filter(|(name, _)| bearing(name) != Bearing::Runtime) {
        let value = match value {
            EnvValue::Literal(value) => value.clone(),
            EnvValue::Workspace(path) => root.join(path).display().to_string(),
        };
        command.push(format!("{name}={value}"));
    }
    if !command.is_empty() {
        command.insert(0, "env".to_owned());
    }
    command.push("cargo".to_owned());
    command.extend(args);
    command
}

/// Prints each grouped step of the workspace's catalog as the JSON line the
/// step runner reads. A cargo test step the workspace cannot run as written
/// fails it, with every such step listed, as no group would hold it.
pub fn print_build_groups() -> Result<(), String> {
    let root = acacia_dev_support::workspace_root()?;
    let steps = catalog_steps(&root)?;
    let inventory = CargoInventory::workspace(&root)?;
    let active = steps
        .iter()
        .filter(|step| step.left_out_reason.is_none())
        .cloned()
        .collect::<Vec<_>>();
    cargo_tests(&inventory, &active).map_err(|errors| errors.join("\n"))?;
    for group in build_groups(&root, &inventory, &steps, &|name| std::env::var(name).ok()) {
        let line = serde_json::to_string(&group)
            .map_err(|error| format!("serialize the group of step `{}`: {error}", group.id))?;
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/step_catalog/build_group/mod.rs"]
mod tests;
