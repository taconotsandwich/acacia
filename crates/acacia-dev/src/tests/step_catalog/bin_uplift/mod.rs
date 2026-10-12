//! A step that runs a workspace bin shares a lane with every step that can
//! replace or remove that bin while it runs, so `--jobs` never swaps the
//! executable under it. The guard reads what each step runs, down to the
//! recipes, scripts, projects and Cargo commands it starts, and what the
//! tests and bins those run reach in the workspace's code.
//!
//! Cargo leaves each bin at `<target folder>/<triple?>/<profile>/<bin>` on
//! every build, and leaves an identical one in place.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

#[path = "cargo.rs"]
mod cargo;
#[path = "effects.rs"]
mod effects;
#[path = "filters.rs"]
mod filters;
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

use effects::{Build, Effects, Reader, Slot};
use reach::Analysis;
use workspace::Workspace;

/// The hosts a step can run on, as (Linux, macOS).
fn hosts(step: &CatalogStep) -> (bool, bool) {
    match step.required_environment() {
        "linux-x86_64" | "linux-kde-gui" => (true, false),
        "macos-aarch64" | "macos-gui" => (false, true),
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
                if seen.insert(id) {
                    if let Some(dependency) = by_id.get(id) {
                        queue.extend(dependency.dependencies.iter().map(String::as_str));
                    }
                }
            }
            (step.id.as_str(), seen)
        })
        .collect()
}

/// Whether `--jobs` may run the two steps at once: never when either runs
/// alone, they share a resource, one waits for the other, or no host runs
/// both.
fn beside(one: &CatalogStep, other: &CatalogStep, before: &BTreeMap<&str, BTreeSet<&str>>) -> bool {
    let apart = one.id == other.id
        || one.exclusive
        || other.exclusive
        || one
            .resources
            .iter()
            .any(|resource| other.resources.contains(resource))
        || before[one.id.as_str()].contains(other.id.as_str())
        || before[other.id.as_str()].contains(one.id.as_str());
    let (one_linux, one_macos) = hosts(one);
    let (other_linux, other_macos) = hosts(other);
    !apart && ((one_linux && other_linux) || (one_macos && other_macos))
}

/// The bins `other` can remove or replace while `user` runs them, when
/// `--jobs` may run the two at once: a removal always can, and a build can
/// unless the user builds the bin itself, the same way and only that way,
/// before it runs it: then the other build finds it fresh.
fn unsafe_slots<'a>(
    (user, used): (&CatalogStep, &'a Effects),
    (other, done): (&CatalogStep, &Effects),
    before: &BTreeMap<&str, BTreeSet<&str>>,
) -> Vec<&'a Slot> {
    if used.uses.is_empty()
        || (done.writes.is_empty() && done.removes.is_empty() && done.clears.is_empty())
        || !beside(user, other, before)
    {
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
        .filter(|slot| {
            let removes = done.removes.iter().any(|removed| removed.meets(slot))
                || done.clears.iter().any(|folder| slot.cleared_by(folder));
            let own = builds(used, slot);
            let writes = builds(done, slot);
            // A user that builds the bin two ways may run either.
            let differs = own.is_empty()
                || writes.iter().any(|build| {
                    matches!(build, Build::Opaque(_)) || own.iter().any(|mine| mine != build)
                });
            removes || (!writes.is_empty() && differs)
        })
        .collect()
}

/// Each pair of steps where the second can remove or replace a bin the
/// first runs, as `user and other: slot`.
fn findings(steps: &[CatalogStep], effects: &[Effects]) -> Vec<String> {
    let before = before(steps);
    let mut found = BTreeSet::new();
    for user in steps.iter().zip(effects) {
        for other in steps.iter().zip(effects) {
            for slot in unsafe_slots(user, other, &before) {
                found.insert(format!("{} and {}: {slot}", user.0.id, other.0.id));
            }
        }
    }
    found.into_iter().collect()
}

/// What the guard reads the live workspace with.
struct Live {
    root: std::path::PathBuf,
    inventory: CargoInventory,
    dump: crate::step_catalog::dump::Dump,
    analysis: Analysis,
}

impl Live {
    fn load() -> Live {
        let root = crate::workspace_root().unwrap();
        let inventory = CargoInventory::workspace(&root).unwrap();
        let dump = crate::step_catalog::dump::read(&root).unwrap();
        let analysis = Analysis::new(Workspace::load(&root).unwrap());
        Live {
            root,
            inventory,
            dump,
            analysis,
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
    let found = findings(&steps, &effects);
    assert!(
        found.is_empty(),
        "steps that can replace or remove a bin another step runs, with no shared `resource=`:\n{}",
        found.join("\n")
    );
}
