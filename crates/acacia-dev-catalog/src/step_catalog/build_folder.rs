//! The build folders under `target/acacia-dev` that only some steps read or
//! write: the fixture rows' shared target folder, the locked wasm-bindgen
//! CLI's build folder, and a target folder cargo test steps pick for
//! themselves. Once the last of those steps has ended, nothing needs it.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_dev_fixtures::{
    acceptance_artifacts::WASM_BINDGEN_BUILD,
    fixtures::{FIXTURE_TARGET, Fixture},
};

use super::{CatalogStep, EnvValue};

/// The folders a cargo test step's build may claim: those it picks inside
/// this one.
const CLAIMABLE: &str = "target/acacia-dev/";

/// The build folder of a step that runs a fixture command, which builds in
/// a folder of its own.
pub(super) fn fixture_folder(step: &CatalogStep) -> Option<&'static str> {
    let command = step.command.iter().map(String::as_str).collect::<Vec<_>>();
    match command.as_slice() {
        [
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            name,
        ] if Fixture::named(name).is_some() => Some(FIXTURE_TARGET),
        [
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "acceptance-wasm-bindgen",
        ] => Some(WASM_BINDGEN_BUILD),
        _ => None,
    }
}

/// Whether a cargo test step's own target folder is one it may claim.
pub(super) fn claimable(folder: &str) -> bool {
    folder.starts_with(CLAIMABLE)
}

/// The users of each folder, by step id, kept when no other step names the
/// folder or a path inside it in its command, its other lines or its
/// environment.
pub(super) fn exclusive_folders<'a>(
    root: &Path,
    steps: &[CatalogStep],
    users: BTreeMap<&'a str, String>,
) -> BTreeMap<&'a str, String> {
    let folders = users.values().cloned().collect::<BTreeSet<_>>();
    let shared = folders
        .into_iter()
        .filter(|folder| {
            steps.iter().any(|step| {
                users.get(step.id.as_str()) != Some(folder) && mentions(root, step, folder)
            })
        })
        .collect::<BTreeSet<_>>();
    users
        .into_iter()
        .filter(|(_, folder)| !shared.contains(folder))
        .collect()
}

fn mentions(root: &Path, step: &CatalogStep, folder: &str) -> bool {
    let inside = |word: &str| {
        let path = Path::new(word);
        let relative = path.strip_prefix(root).unwrap_or(path);
        relative.starts_with(folder)
    };
    let words = step
        .lines
        .iter()
        .flatten()
        .chain(&step.command)
        .map(String::as_str);
    let values = step.env.values().map(|value| match value {
        EnvValue::Literal(value) | EnvValue::Workspace(value) => value.as_str(),
    });
    words
        .chain(values)
        .any(|word| inside(word) || word.split_once('=').is_some_and(|(_, value)| inside(value)))
}
