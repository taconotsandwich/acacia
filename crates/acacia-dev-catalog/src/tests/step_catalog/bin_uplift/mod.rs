//! A step that runs a workspace bin shares a lane with every step that can
//! replace or remove that bin while it runs, so `--jobs` never swaps the
//! executable under it. The guard reads what each step runs, down to the
//! recipes, scripts, projects and Cargo commands it starts, and what the
//! tests and bins those run reach in the workspace's code.
//!
//! Cargo leaves each bin at `<target folder>/<triple?>/<profile>/<bin>` on
//! every build. On Linux it hard-links the bin there and leaves an identical
//! one in place; on macOS it copies it again even when it is unchanged.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::*;
use crate::rows::BIN_LANES;

#[path = "cargo.rs"]
mod cargo;
#[path = "effects.rs"]
mod effects;
#[path = "filters.rs"]
mod filters;
#[path = "fixture_commands.rs"]
mod fixture_commands;
#[path = "fixtures.rs"]
mod fixtures;
#[path = "just.rs"]
mod just;
#[path = "msbuild.rs"]
mod msbuild;
#[path = "names.rs"]
mod names;
#[path = "program.rs"]
mod program;
#[path = "reach.rs"]
mod reach;
#[path = "shell.rs"]
mod shell;
#[path = "sites.rs"]
mod sites;
#[path = "source.rs"]
mod source;
#[path = "variables.rs"]
mod variables;
#[path = "workspace.rs"]
mod workspace;

use effects::{Build, Effects, Reader, Slot, Via};
use reach::Analysis;
use workspace::Workspace;

/// The runner `cargo run` starts a macOS bin through: it execs a stable copy
/// of the bin, so a build that copies the same bin again cannot replace it
/// while it starts.
const MACOS_RUNNER: &str = ".config/cargo/stable-exec";

/// Whether the workspace's Cargo configuration starts macOS bins through
/// [`MACOS_RUNNER`].
fn macos_runner(root: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(root.join(".cargo/config.toml")) else {
        return false;
    };
    let Ok(config) = text.parse::<toml::Table>() else {
        return false;
    };
    let runner = config
        .get("target")
        .and_then(|targets| targets.get("aarch64-apple-darwin"))
        .and_then(|target| target.get("runner"))
        .and_then(toml::Value::as_str);
    runner == Some(MACOS_RUNNER) && root.join(MACOS_RUNNER).is_file()
}

/// The hosts a step can run on, as (Linux, macOS).
fn hosts(step: &CatalogStep) -> (bool, bool) {
    match step.required_environment() {
        "linux-x86_64" | "linux-kde-gui" | "net" | "ui" => (true, false),
        "macos-aarch64" | "macos-gui" | "ios" => (false, true),
        "linux-aarch64" | "windows" => (false, false),
        _ => (true, true),
    }
}

/// Each step's ids of the steps that finish before it starts.
fn before(steps: &[CatalogStep]) -> BTreeMap<&str, BTreeSet<&str>> {
    let by_id = steps
        .iter()
        .map(|step| (step.id.as_str(), step))
        .collect::<BTreeMap<_, _>>();
    steps
        .iter()
        .map(|step| {
            let mut seen = BTreeSet::new();
            let mut queue = step
                .dependencies
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            while let Some(id) = queue.pop() {
                if seen.insert(id)
                    && let Some(dependency) = by_id.get(id)
                {
                    queue.extend(dependency.dependencies.iter().map(String::as_str));
                }
            }
            (step.id.as_str(), seen)
        })
        .collect()
}

/// The hosts on which `--jobs` may run the two steps at once, as (Linux,
/// macOS): never when either runs alone, they share a resource, or one
/// waits for the other.
fn beside(
    one: &CatalogStep,
    other: &CatalogStep,
    before: &BTreeMap<&str, BTreeSet<&str>>,
) -> (bool, bool) {
    let apart = one.id == other.id
        || one.exclusive
        || other.exclusive
        || one
            .resources
            .iter()
            .any(|resource| other.resources.contains(resource))
        || before[one.id.as_str()].contains(other.id.as_str())
        || before[other.id.as_str()].contains(one.id.as_str());
    if apart {
        return (false, false);
    }
    let (one_linux, one_macos) = hosts(one);
    let (other_linux, other_macos) = hosts(other);
    (one_linux && other_linux, one_macos && other_macos)
}

/// The bins `other` can remove or replace while `user` runs them, when
/// `--jobs` may run the two at once:
/// - a removal always can;
/// - on Linux, a build can unless the user builds the bin itself, the same
///   way and only that way, before it runs it: then the other build finds
///   it fresh;
/// - on macOS, any build can, save that `cargo run` through the runner is
///   as safe as on Linux.
fn unsafe_slots<'a>(
    (user, used): (&CatalogStep, &'a Effects),
    (other, done): (&CatalogStep, &Effects),
    before: &BTreeMap<&str, BTreeSet<&str>>,
    runner: bool,
) -> Vec<&'a Slot> {
    if used.uses.is_empty()
        || (done.writes.is_empty() && done.removes.is_empty() && done.clears.is_empty())
    {
        return Vec::new();
    }
    let (linux, macos) = beside(user, other, before);
    if !linux && !macos {
        return Vec::new();
    }
    let builds = |effects: &Effects, slot: &Slot| {
        effects
            .writes
            .iter()
            .filter(|(written, _)| written.meets(slot))
            .map(|(_, build)| build.clone())
            .collect::<BTreeSet<_>>()
    };
    used.uses
        .iter()
        .filter(|(slot, via)| {
            let removes = done.removes.iter().any(|removed| removed.meets(slot))
                || done.clears.iter().any(|folder| slot.cleared_by(folder));
            let own = builds(used, slot);
            let writes = builds(done, slot);
            // A user that builds the bin two ways may run either.
            let differs = own.is_empty()
                || writes.iter().any(|build| {
                    matches!(build, Build::Opaque(_)) || own.iter().any(|mine| mine != build)
                });
            let copies = **via == Via::Exec || !runner;
            let replaces =
                !writes.is_empty() && ((linux && differs) || (macos && (differs || copies)));
            removes || replaces
        })
        .map(|(slot, _)| slot)
        .collect()
}

/// Each pair of steps where the second can remove or replace a bin the
/// first runs, as `user and other: slot`.
fn findings(steps: &[CatalogStep], effects: &[Effects], runner: bool) -> Vec<String> {
    let before = before(steps);
    let mut found = BTreeSet::new();
    for user in steps.iter().zip(effects) {
        for other in steps.iter().zip(effects) {
            for slot in unsafe_slots(user, other, &before, runner) {
                found.insert(format!("{} and {}: {slot}", user.0.id, other.0.id));
            }
        }
    }
    found.into_iter().collect()
}

/// Each step that holds one of `lanes` and needs it not: without it, no
/// pair with the step is unsafe.
fn idle(
    steps: &[CatalogStep],
    effects: &[Effects],
    runner: bool,
    lanes: &BTreeSet<&str>,
) -> Vec<String> {
    let before = before(steps);
    let mut idle = Vec::new();
    for (step, own) in steps.iter().zip(effects) {
        for lane in step
            .resources
            .iter()
            .filter(|resource| lanes.contains(resource.as_str()))
        {
            let mut alone = step.clone();
            alone.resources.retain(|resource| resource != lane);
            let alone = (&alone, own);
            let needed = steps.iter().zip(effects).any(|other| {
                !unsafe_slots(alone, other, &before, runner).is_empty()
                    || !unsafe_slots(other, alone, &before, runner).is_empty()
            });
            if !needed {
                idle.push(format!("{}: {lane}", step.id));
            }
        }
    }
    idle
}

static LIVE_WORKSPACE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the guard reads the live workspace with.
struct Live {
    root: std::path::PathBuf,
    inventory: CargoInventory,
    dump: crate::step_catalog::dump::Dump,
    analysis: Analysis,
    _workspace_guard: std::sync::MutexGuard<'static, ()>,
}

impl Live {
    fn load() -> Live {
        let guard = LIVE_WORKSPACE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = acacia_dev_support::workspace_root().unwrap();
        let inventory = CargoInventory::workspace(&root).unwrap();
        let dump = crate::step_catalog::dump::read(&root).unwrap();
        let analysis = Analysis::new(Workspace::load(&root).unwrap());
        Live {
            root,
            inventory,
            dump,
            analysis,
            _workspace_guard: guard,
        }
    }

    /// Each step's effects, and every error reading them.
    fn effects(&self, steps: &[CatalogStep]) -> (Vec<Effects>, Vec<String>) {
        let reader = Reader {
            root: &self.root,
            inventory: &self.inventory,
            dump: Some(&self.dump),
            analysis: &self.analysis,
        };
        let mut errors = Vec::new();
        let effects = steps
            .iter()
            .map(|step| {
                let effects = reader.step(step);
                errors.extend(
                    effects
                        .errors
                        .iter()
                        .map(|error| format!("{}: {error}", step.id)),
                );
                effects
            })
            .collect();
        (effects, errors)
    }
}

#[test]
fn every_bin_a_step_runs_is_safe_from_the_steps_beside_it() {
    let live = Live::load();
    let steps = live_catalog_steps();
    let (effects, errors) = live.effects(&steps);
    assert!(
        errors.is_empty(),
        "the guard cannot read:\n{}",
        errors.join("\n")
    );
    let runner = macos_runner(&live.root);
    let found = findings(&steps, &effects, runner);
    assert!(
        found.is_empty(),
        "steps that can replace or remove a bin another step runs, with no shared `resource=`:\n{}",
        found.join("\n")
    );
    let lanes = BIN_LANES
        .iter()
        .map(|(_, lane)| *lane)
        .collect::<BTreeSet<_>>();
    let idle = idle(&steps, &effects, runner, &lanes);
    assert!(
        idle.is_empty(),
        "steps that hold a bin lane they do not need:\n{}",
        idle.join("\n")
    );
}

#[path = "executable_scripts.rs"]
mod executable_scripts;
