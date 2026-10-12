//! What a Cargo command does to bins: where it leaves them, how it builds
//! them, and what the bin it runs, or the tests it runs, start.

use std::collections::{BTreeMap, BTreeSet};

use super::effects::{Build, Effects, Env, Place, Reader, Slot};
use super::filters;
use super::reach::{every_test, Target};
use super::sites::Site;
use crate::cargo_inventory::InventoryKind;
use crate::cargo_selection::{
    cargo_command_selection, command_selection, custom_harness_command_selection, enabled_features,
    CargoCommandSelection, CargoSelectionCommand, CargoTargetSelector, ExecutingTarget,
};
use crate::step_catalog::cargo_test::cargo_test;
use crate::step_catalog::CatalogStep;

/// Options before the subcommand that change nothing a bin depends on.
const QUIET: [&str; 8] = [
    "-q",
    "--quiet",
    "-v",
    "-vv",
    "--verbose",
    "--locked",
    "--offline",
    "--frozen",
];

/// Subcommands that leave no bin.
const CHECKING: [&str; 19] = [
    "check",
    "c",
    "clippy",
    "doc",
    "d",
    "fmt",
    "tree",
    "metadata",
    "deny",
    "machete",
    "fetch",
    "update",
    "generate-lockfile",
    "locate-project",
    "pkgid",
    "verify-project",
    "version",
    "search",
    "help",
];

/// A path relative to the root: `None` for one outside it or one the guard
/// cannot name, such as a temporary folder.
fn relative(path: &str) -> Option<String> {
    if path.starts_with('/') || path.contains("<$") {
        return None;
    }
    let path = path.trim_start_matches("./").trim_end_matches('/');
    Some(if path.is_empty() { "." } else { path }.to_owned())
}

fn variable(env: &Env, name: &str) -> Option<String> {
    env.get(name).cloned().flatten()
}

/// The target folder Cargo uses under `env`, unless `chosen` names one.
fn target_dir(chosen: Option<&str>, env: &Env) -> Option<String> {
    let folder = chosen
        .map(str::to_owned)
        .or_else(|| variable(env, "CARGO_TARGET_DIR"))
        .or_else(|| variable(env, "CARGO_BUILD_TARGET_DIR"))
        .unwrap_or_else(|| "target".to_owned());
    relative(&folder)
}

/// Where Cargo leaves the bins of `profile`'s folder.
pub(super) fn profile_folder(
    chosen: Option<&str>,
    triple: Option<&str>,
    profile: &str,
    env: &Env,
) -> Option<String> {
    let target_dir = target_dir(chosen, env)?;
    let triple = triple
        .map(str::to_owned)
        .or_else(|| variable(env, "CARGO_BUILD_TARGET"));
    Some(match triple {
        Some(triple) => format!("{target_dir}/{triple}/{profile}"),
        None => format!("{target_dir}/{profile}"),
    })
}

/// The folder a profile's output goes to.
fn profile<'a>(cargo: &CargoCommandSelection<'a>) -> &'a str {
    match (cargo.release, cargo.profile) {
        (true, _) | (false, Some("release" | "bench")) => "release",
        (false, None | Some("dev" | "test")) => "debug",
        (false, Some(other)) => other,
    }
}

fn folder(cargo: &CargoCommandSelection<'_>, env: &Env) -> Option<String> {
    profile_folder(cargo.target_dir, cargo.target, profile(cargo), env)
}

/// Whether an environment variable a step sets or removes changes what Cargo
/// builds: the profile and compiler settings, and the variables a workspace
/// build script watches (`rerun-if-env-changed`). A variable only the tests
/// read at run time leaves the binary as it is.
fn changes_build(name: &str) -> bool {
    const WATCHED: [&str; 13] = [
        "ACACIA_ENGINE_IDENTITY",
        "ACACIA_SHADER_LIBRARY_PATH",
        "CARGO_BUILD_RUSTC",
        "CARGO_BUILD_RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_HOME",
        "CARGO_INCREMENTAL",
        "HOME",
        "RUSTC",
        "RUSTDOCFLAGS",
        "RUSTFLAGS",
        "RUSTUP_TOOLCHAIN",
        "USERPROFILE",
    ];
    let target_setting = name.strip_prefix("CARGO_TARGET_").is_some_and(|rest| {
        rest.ends_with("_RUSTFLAGS") || rest.ends_with("_LINKER") || rest.ends_with("_RUNNER")
    });
    name.starts_with("CARGO_PROFILE_") || target_setting || WATCHED.contains(&name)
}

impl Reader<'_> {
    /// The folder a Cargo call a bin or test makes uses, from the
    /// environment it inherits.
    pub(super) fn inherited_folder(&self, env: &Env, profile: &str) -> Option<String> {
        profile_folder(None, None, profile, env)
    }

    pub(super) fn cargo(&self, args: &[String], env: &Env, effects: &mut Effects, depth: usize) {
        let mut env = env.clone();
        let mut configs = Vec::new();
        let mut words = args;
        while let Some(first) = words.first() {
            if let Some(toolchain) = first.strip_prefix('+') {
                env.insert("RUSTUP_TOOLCHAIN".to_owned(), Some(toolchain.to_owned()));
            } else if first == "--config" || first == "-Z" {
                configs.push(format!(
                    "{first} {}",
                    words.get(1).map_or("", String::as_str)
                ));
                words = words.get(2..).unwrap_or_default();
                continue;
            } else if first == "--color" {
                words = words.get(2..).unwrap_or_default();
                continue;
            } else if !QUIET.contains(&first.as_str()) {
                break;
            }
            words = &words[1..];
        }
        let Some((subcommand, rest)) = words.split_first() else {
            return;
        };
        let full = match subcommand.as_str() {
            "b" => "build",
            "t" => "test",
            "r" => "run",
            other => other,
        };
        let line = std::iter::once(full)
            .chain(rest.iter().map(String::as_str))
            .collect::<Vec<_>>();
        let call = Call {
            env: &env,
            configs: &configs,
            depth,
        };
        let result = match full {
            "build" => self.build_bins(&line, &call, effects),
            "test" => self.test(&line, &call, effects),
            "nextest" if rest.first().is_some_and(|word| word == "run") => {
                self.test(&line, &call, effects)
            }
            "run" => self.run(&line, &call, effects),
            "llvm-cov" => self.llvm_cov(rest, &call, effects),
            "hack" => match rest.iter().find(|word| !word.starts_with('-')) {
                Some(inner) if CHECKING.contains(&inner.as_str()) => Ok(()),
                _ => Err(
                    "the guard reads only `cargo hack` subcommands that leave no bin".to_owned(),
                ),
            },
            other if CHECKING.contains(&other) => Ok(()),
            _ => Err("the guard cannot tell what this subcommand builds".to_owned()),
        };
        if let Err(error) = result {
            effects
                .errors
                .push(format!("`cargo {}`: {error}", args.join(" ")));
        }
    }

    /// The packages a command selects: those it names, the one its manifest
    /// names, or, in the virtual workspace, every member it does not exclude.
    fn packages(&self, cargo: &CargoCommandSelection<'_>) -> Result<Vec<String>, String> {
        let members = &self.analysis.workspace.members;
        if !cargo.packages.is_empty() {
            return cargo
                .packages
                .iter()
                .map(|package| {
                    members
                        .contains_key(*package)
                        .then(|| (*package).to_owned())
                        .ok_or_else(|| format!("no workspace package `{package}`"))
                })
                .collect();
        }
        if let Some(manifest) = cargo.manifest_path {
            let manifest = manifest.trim_start_matches("./");
            if manifest != "Cargo.toml" {
                return members
                    .iter()
                    .find(|(_, member)| member.manifest == manifest)
                    .map(|(package, _)| vec![package.clone()])
                    .ok_or_else(|| format!("no workspace package at `{manifest}`"));
            }
        }
        Ok(members
            .keys()
            .filter(|package| !cargo.excludes.contains(&package.as_str()))
            .cloned()
            .collect())
    }

    /// How a command builds `packages`' bins: the features it enables in
    /// each, and what in its environment and configuration changes the
    /// build.
    fn identity(
        &self,
        cargo: &CargoCommandSelection<'_>,
        packages: &[String],
        call: &Call<'_>,
    ) -> Build {
        let requested = cargo
            .features
            .iter()
            .flat_map(|raw| raw.split([',', ' ']))
            .filter(|feature| !feature.is_empty())
            .collect::<Vec<_>>();
        let packages = packages
            .iter()
            .map(|name| {
                let mut features = self
                    .inventory
                    .packages
                    .get(name)
                    .and_then(|package| enabled_features(name, package, cargo).ok())
                    .unwrap_or_else(|| {
                        let mut raw = requested
                            .iter()
                            .map(|feature| format!("?{feature}"))
                            .collect::<BTreeSet<_>>();
                        raw.extend(cargo.no_default_features.then(|| "?no-default".to_owned()));
                        raw.extend(cargo.all_features.then(|| "?all".to_owned()));
                        raw
                    });
                // Another package's features change what the bin links.
                let own = format!("{name}/");
                features.extend(
                    requested
                        .iter()
                        .filter(|feature| feature.contains('/') && !feature.starts_with(&own))
                        .map(|feature| (*feature).to_owned()),
                );
                (name.clone(), features)
            })
            .collect();
        let env = call
            .env
            .iter()
            .filter(|(name, _)| changes_build(name))
            .map(|(name, value)| match value {
                Some(value) => format!("{name}={value}"),
                None => format!("-{name}"),
            })
            .chain(call.configs.iter().cloned())
            .chain(
                cargo
                    .configs
                    .iter()
                    .map(|config| format!("--config {config}")),
            )
            .collect();
        Build::Cargo { packages, env }
    }

    /// `cargo build`: every bin of each package it selects for the default,
    /// `--bins` and the test targets, which need them; one by `--bin`.
    fn build_bins(
        &self,
        line: &[&str],
        call: &Call<'_>,
        effects: &mut Effects,
    ) -> Result<(), String> {
        let selection = cargo_command_selection(CargoSelectionCommand::Build, line)?;
        let cargo = &selection.cargo;
        let packages = self.packages(cargo)?;
        let mut every = cargo.targets.is_empty();
        let mut named = BTreeSet::new();
        for target in &cargo.targets {
            match target {
                CargoTargetSelector::Bin(bin) => {
                    named.insert(*bin);
                }
                CargoTargetSelector::Bins
                | CargoTargetSelector::AllTargets
                | CargoTargetSelector::Tests
                | CargoTargetSelector::IntegrationTest(_)
                | CargoTargetSelector::Benches
                | CargoTargetSelector::Bench(_) => every = true,
                CargoTargetSelector::Examples
                | CargoTargetSelector::Example(_)
                | CargoTargetSelector::Lib
                | CargoTargetSelector::Doc => {}
            }
        }
        let Some(folder) = folder(cargo, call.env) else {
            return Ok(());
        };
        let build = self.identity(cargo, &packages, call);
        for package in &packages {
            for bin in &self.analysis.workspace.members[package].bins {
                if every || named.contains(bin.as_str()) {
                    let slot = Slot {
                        folder: folder.clone(),
                        bin: bin.clone(),
                        under: false,
                    };
                    effects.writes.insert((slot, build.clone()));
                }
            }
        }
        Ok(())
    }

    /// `cargo test` and `cargo nextest run`: the package's bins when it
    /// builds a target that needs them, then what the tests it selects
    /// start, from the profile folder they run beside.
    fn test(&self, line: &[&str], call: &Call<'_>, effects: &mut Effects) -> Result<(), String> {
        let step = CatalogStep {
            id: "cargo".to_owned(),
            tiers: Vec::new(),
            host: None,
            probe: None,
            resources: Vec::new(),
            exclusive: false,
            kind: None,
            env: BTreeMap::new(),
            unset: Vec::new(),
            command: std::iter::once("cargo")
                .chain(line.iter().copied())
                .map(str::to_owned)
                .collect(),
            lines: Vec::new(),
            dependencies: Vec::new(),
        };
        let test = cargo_test(self.inventory, &step)
            .ok_or_else(|| "not a test command".to_owned())?
            .map_err(|errors| errors.join("; "))?;
        let selection = if test.custom {
            custom_harness_command_selection(line)
        } else {
            command_selection(line)
        }?;
        let cargo = &selection.cargo;
        let Some(folder) = folder(cargo, call.env) else {
            return Ok(());
        };
        let needs_bins = test.targets.iter().any(|target| {
            matches!(
                target,
                ExecutingTarget::IntegrationTest(_)
                    | ExecutingTarget::CustomHarness(_)
                    | ExecutingTarget::Bench(_)
            )
        });
        if needs_bins {
            let build = self.identity(cargo, std::slice::from_ref(&test.package), call);
            for bin in &self.analysis.workspace.members[&test.package].bins {
                let slot = Slot {
                    folder: folder.clone(),
                    bin: bin.clone(),
                    under: false,
                };
                effects.writes.insert((slot, build.clone()));
            }
        }
        if cargo.execution_flags.contains(&"--no-run") {
            return Ok(());
        }
        let harness = line
            .iter()
            .skip_while(|word| **word != "--")
            .skip(1)
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>();
        let place = Place {
            folder,
            under: false,
        };
        let analysis = self.analysis;
        for target in &test.targets {
            let sites = match target {
                ExecutingTarget::Library => {
                    analysis.krate(&test.package, Target::Library).map(|krate| {
                        analysis.tests(krate, |name, ignored| {
                            filters::selects(&selection, name, ignored)
                        })
                    })
                }
                ExecutingTarget::Binary(name) => analysis
                    .krate(&test.package, Target::Binary(name))
                    .map(|krate| {
                        analysis.tests(krate, |name, ignored| {
                            filters::selects(&selection, name, ignored)
                        })
                    }),
                ExecutingTarget::IntegrationTest(name) | ExecutingTarget::Bench(name) => analysis
                    .krate(&test.package, Target::Test(name))
                    .map(|krate| {
                        analysis.tests(krate, |name, ignored| {
                            filters::selects(&selection, name, ignored)
                        })
                    }),
                ExecutingTarget::CustomHarness(name) => analysis
                    .krate(&test.package, Target::Test(name))
                    .map(|krate| analysis.main(krate, &harness)),
                // Doc tests compile from comments, which the guard does not
                // read; Cargo builds examples but does not run them.
                ExecutingTarget::DocTests(_)
                | ExecutingTarget::Example(_)
                | ExecutingTarget::Unsupported(_) => None,
            };
            for site in sites.into_iter().flatten() {
                self.site(&site, &place, true, call.env, effects, call.depth + 1);
            }
        }
        Ok(())
    }

    /// `cargo run`: the one bin it builds, which it starts as soon as Cargo
    /// leaves it, with the words after `--`.
    fn run(&self, line: &[&str], call: &Call<'_>, effects: &mut Effects) -> Result<(), String> {
        let split = line
            .iter()
            .position(|word| *word == "--")
            .unwrap_or(line.len());
        let mut build = line[..split].to_vec();
        build[0] = "build";
        let selection = cargo_command_selection(CargoSelectionCommand::Build, &build)?;
        let cargo = &selection.cargo;
        let packages = self.packages(cargo)?;
        let [package] = packages.as_slice() else {
            return Err("`cargo run` selects no one package".to_owned());
        };
        let member = &self.analysis.workspace.members[package];
        let bin = match cargo.targets.as_slice() {
            [CargoTargetSelector::Bin(bin)] => (*bin).to_owned(),
            [CargoTargetSelector::Example(_)] => return Ok(()),
            [] => member
                .default_run
                .clone()
                .or_else(|| match member.bins.as_slice() {
                    [bin] => Some(bin.clone()),
                    _ => None,
                })
                .ok_or_else(|| format!("`cargo run` of `{package}` names no bin"))?,
            _ => return Err("`cargo run` selects no one bin".to_owned()),
        };
        let Some(folder) = folder(cargo, call.env) else {
            return Ok(());
        };
        let slot = Slot {
            folder,
            bin,
            under: false,
        };
        effects
            .writes
            .insert((slot.clone(), self.identity(cargo, &packages, call)));
        effects.uses.insert(slot.clone());
        let words = line
            .get(split + 1..)
            .unwrap_or_default()
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>();
        self.follow(&slot, &words, call.env, effects, call.depth);
        Ok(())
    }

    /// `cargo llvm-cov`: `clean` removes its folder, `report` reads what a
    /// run left, and a run builds the selected packages instrumented, beside
    /// every other build, and runs all their tests.
    fn llvm_cov(
        &self,
        rest: &[String],
        call: &Call<'_>,
        effects: &mut Effects,
    ) -> Result<(), String> {
        let Some(root) = target_dir(None, call.env) else {
            return Ok(());
        };
        let folder = format!("{root}/llvm-cov-target");
        match rest.first().map(String::as_str) {
            Some("clean") => {
                effects.clears.insert(folder);
                return Ok(());
            }
            Some("report") => return Ok(()),
            _ => {}
        }
        let members = &self.analysis.workspace.members;
        let mut packages = BTreeSet::new();
        for (at, word) in rest.iter().enumerate() {
            match word.as_str() {
                "--workspace" | "--all" => packages.extend(members.keys().cloned()),
                // Cargo rejects an empty package before it builds anything.
                "-p" | "--package" => packages.extend(
                    rest.get(at + 1)
                        .filter(|package| !package.is_empty())
                        .cloned(),
                ),
                _ => {}
            }
        }
        let place = Place {
            folder: format!("{folder}/debug"),
            under: false,
        };
        for package in &packages {
            let member = members
                .get(package)
                .ok_or_else(|| format!("no workspace package `{package}`"))?;
            for bin in &member.bins {
                let build = Build::Opaque("cargo llvm-cov".to_owned());
                effects.writes.insert((place.slot(bin), build));
            }
            for site in self.package_tests(package) {
                self.site(&site, &place, true, call.env, effects, call.depth + 1);
            }
        }
        Ok(())
    }

    /// What every test of a package starts, as `cargo test` runs them all.
    fn package_tests(&self, package: &str) -> BTreeSet<Site> {
        let analysis = self.analysis;
        let mut sites = BTreeSet::new();
        let Some(inventory) = self.inventory.packages.get(package) else {
            return sites;
        };
        for target in &inventory.targets {
            let (selected, custom) = match target.kind {
                InventoryKind::Library => (Target::Library, false),
                InventoryKind::Binary => (Target::Binary(&target.name), false),
                InventoryKind::IntegrationTest | InventoryKind::Bench => {
                    (Target::Test(&target.name), false)
                }
                InventoryKind::CustomHarness => (Target::Test(&target.name), true),
                _ => continue,
            };
            let Some(krate) = analysis.krate(package, selected) else {
                continue;
            };
            sites.extend(if custom {
                analysis.main(krate, &[])
            } else {
                analysis.tests(krate, every_test)
            });
        }
        sites
    }
}

/// What a Cargo command runs under: its environment, the configuration its
/// global options give, and how deep commands have started it.
struct Call<'a> {
    env: &'a Env,
    configs: &'a [String],
    depth: usize,
}
