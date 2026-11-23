//! What a Cargo command does to bins: where it leaves them, how it builds
//! them, and what the bin it runs, or the tests it runs, start.

use std::collections::{BTreeMap, BTreeSet};

use super::effects::{Build, Effects, Env, Place, Reader, Slot, Via};
use super::filters;
use super::program::Compiler;
use super::reach::{Target, every_test};
use super::sites::Site;
use super::variables::changes_build;
use crate::cargo_inventory::InventoryKind;
use crate::cargo_selection::{
    CargoCommandSelection, CargoSelectionCommand, CargoTargetSelector, ExecutingTarget,
    cargo_command_selection, command_selection, custom_harness_command_selection,
    default_executing_targets, enabled_features, explicitly_selected_targets,
};
use crate::step_catalog::CatalogStep;
use crate::step_catalog::cargo_test::cargo_test;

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

#[path = "cargo_targets.rs"]
mod cargo_targets;
#[path = "compiler_features.rs"]
mod compiler_features;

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
    /// each, whether it unifies development dependencies' features as tests
    /// do, and what in its environment and configuration changes the build.
    fn identity(
        &self,
        cargo: &CargoCommandSelection<'_>,
        packages: &[String],
        test: bool,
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
        let watched = &self.analysis.workspace.watched;
        let env = call
            .env
            .iter()
            .filter(|(name, _)| changes_build(name, watched))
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
        Build::Cargo {
            packages,
            test,
            env,
        }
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
        let mut every = cargo.targets.is_empty();
        let mut named = BTreeSet::new();
        let mut test = false;
        for target in &cargo.targets {
            match target {
                CargoTargetSelector::Bin(bin) => {
                    named.insert(*bin);
                }
                CargoTargetSelector::Bins => every = true,
                CargoTargetSelector::AllTargets
                | CargoTargetSelector::Tests
                | CargoTargetSelector::IntegrationTest(_)
                | CargoTargetSelector::Benches
                | CargoTargetSelector::Bench(_) => {
                    every = true;
                    test = true;
                }
                CargoTargetSelector::Examples | CargoTargetSelector::Example(_) => test = true,
                CargoTargetSelector::Lib | CargoTargetSelector::Doc => {}
            }
        }
        // A build that selects no bin leaves none, whatever packages it
        // builds, such as a library of another workspace.
        if !every && named.is_empty() {
            return Ok(());
        }
        let packages = self.packages(cargo)?;
        let Some(folder) = folder(cargo, call.env) else {
            return Ok(());
        };
        let build = self.identity(cargo, &packages, test, call);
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
            host: "any".to_owned(),
            probes: Vec::new(),
            needs: Vec::new(),
            resources: Vec::new(),
            kind: None,
            packages: Vec::new(),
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
        let build = self.identity(cargo, std::slice::from_ref(&test.package), true, call);
        let compiler = self.compiler(cargo, &test.package, &build, true, call);
        if needs_bins {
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
                        analysis.tests(
                            krate,
                            |name, ignored| filters::selects(&selection, name, ignored),
                            compiler.features.as_ref(),
                        )
                    })
                }
                ExecutingTarget::Binary(name) => analysis
                    .krate(&test.package, Target::Binary(name))
                    .map(|krate| {
                        analysis.tests(
                            krate,
                            |name, ignored| filters::selects(&selection, name, ignored),
                            compiler.features.as_ref(),
                        )
                    }),
                ExecutingTarget::Example(name) => analysis
                    .krate(&test.package, Target::Example(name))
                    .map(|krate| {
                        analysis.tests(
                            krate,
                            |name, ignored| filters::selects(&selection, name, ignored),
                            compiler.features.as_ref(),
                        )
                    }),
                ExecutingTarget::IntegrationTest(name) | ExecutingTarget::Bench(name) => analysis
                    .krate(&test.package, Target::Test(name))
                    .map(|krate| {
                        analysis.tests(
                            krate,
                            |name, ignored| filters::selects(&selection, name, ignored),
                            compiler.features.as_ref(),
                        )
                    }),
                ExecutingTarget::CustomHarness(name) => analysis
                    .krate(&test.package, Target::Test(name))
                    .map(|krate| analysis.main(krate, &harness, compiler.features.as_ref())),
                // Doc tests compile from comments, which the guard does not read.
                ExecutingTarget::DocTests(_) | ExecutingTarget::Unsupported(_) => None,
            };
            for site in sites.into_iter().flatten() {
                self.site(&site, &place, &compiler, call.env, effects, call.depth + 1);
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
        let build = self.identity(cargo, &packages, false, call);
        let compiler = self.compiler(cargo, package, &build, false, call);
        effects.writes.insert((slot.clone(), build));
        effects.uses(slot.clone(), Via::Run);
        let words = line
            .get(split + 1..)
            .unwrap_or_default()
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>();
        self.follow(
            &slot,
            &words,
            compiler.features.as_ref(),
            call.env,
            effects,
            call.depth,
        );
        Ok(())
    }

    /// Coverage uses the ordinary Cargo test admission, without doctests.
    /// Its instrumented binaries live apart from ordinary test builds.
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
            Some("nextest") => return Err("coverage nextest selection is not modeled".to_owned()),
            _ => {}
        }
        let rest = if rest.first().is_some_and(|word| word == "test") {
            &rest[1..]
        } else {
            rest
        };
        let split = rest
            .iter()
            .position(|word| word == "--")
            .unwrap_or(rest.len());
        // Cargo rejects a known empty package before any build or execution.
        if rest[..split]
            .windows(2)
            .any(|pair| matches!(pair[0].as_str(), "-p" | "--package") && pair[1].is_empty())
        {
            return Ok(());
        }
        let line = std::iter::once("test")
            .chain(rest.iter().enumerate().filter_map(|(at, word)| {
                (at >= split || word != "--no-report").then_some(word.as_str())
            }))
            .collect::<Vec<_>>();
        let selection = command_selection(&line)?;
        let cargo = &selection.cargo;
        let packages = self.packages(cargo)?;
        let Some(folder) = profile_folder(Some(&folder), cargo.target, profile(cargo), call.env)
        else {
            return Ok(());
        };
        let place = Place {
            folder,
            under: false,
        };
        for package in &packages {
            let inventory = &self.inventory.packages[package];
            let enabled = enabled_features(package, inventory, cargo)?;
            let targets = if cargo.targets.is_empty() {
                default_executing_targets(inventory, &enabled, false)
            } else {
                explicitly_selected_targets(inventory, &enabled, cargo)
                    .into_iter()
                    .collect()
            };
            let needs_bins = targets.iter().any(|target| {
                matches!(
                    target,
                    ExecutingTarget::IntegrationTest(_)
                        | ExecutingTarget::CustomHarness(_)
                        | ExecutingTarget::Bench(_)
                )
            });
            if needs_bins {
                for target in &inventory.targets {
                    if target.kind == InventoryKind::Binary
                        && target.feature_configuration_matches(&enabled)
                    {
                        effects.writes.insert((
                            place.slot(&target.name),
                            Build::Opaque("cargo llvm-cov".to_owned()),
                        ));
                    }
                }
            }
            if !cargo.execution_flags.contains(&"--no-run") {
                let compiler = Compiler {
                    test: true,
                    features: None,
                };
                for site in self.package_tests(package, &targets) {
                    self.site(&site, &place, &compiler, call.env, effects, call.depth + 1);
                }
            }
        }
        Ok(())
    }
}

/// What a Cargo command runs under: its environment, the configuration its
/// global options give, and how deep commands have started it.
struct Call<'a> {
    env: &'a Env,
    configs: &'a [String],
    depth: usize,
}
