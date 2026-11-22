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
    fixtures::{FIXTURE_TARGET, FIXTURES, Fixture},
};

use super::{CatalogStep, EnvValue};

/// The folders a cargo test step's build may claim: those it picks inside
/// this one.
const CLAIMABLE: &str = "target/acacia-dev/";

/// The build folder of a step that runs a fixture command, which builds in
/// a folder of its own.
pub(super) fn fixture_folder(step: &CatalogStep) -> Option<&'static str> {
    if fixture(step).is_some() {
        Some(FIXTURE_TARGET)
    } else if super::body::cargo_words(&step.command)
        == [
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "acceptance-wasm-bindgen",
        ]
    {
        Some(WASM_BINDGEN_BUILD)
    } else {
        None
    }
}

fn fixture(step: &CatalogStep) -> Option<&'static Fixture> {
    let command = super::body::cargo_words(&step.command);
    match command.as_slice() {
        [
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            name,
        ] => Fixture::named(name),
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

pub(super) fn mentions(root: &Path, step: &CatalogStep, folder: &str) -> bool {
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

// These trees have consumers as well as producers. Diagnostic reports and
// run logs deliberately stay outside this list.
const CONSUMED: &[&str] = &[
    "target/acacia-dev/runtime-wasm32",
    "target/acacia-dev/nostd-host",
    "target/acacia-dev/feature-coverage",
    "target/acacia-dev/editor-declarations",
    "target/acacia-dev/acceptance-target-runtime",
    "target/acacia-dev/acceptance-wasm-bindgen/bin",
    "target/acacia-dev/managed-network-api",
    "target/acacia-dev/managed-network-browser-contract",
    "target/acacia-dev/managed-browser-network-contract",
    "target/acacia-dev/managed-testing",
];

// These steps build inside their tools or tests, so their recipe does not
// spell out the build path.
const HIDDEN: &[(&str, &[&str])] = &[
    (
        "target/acacia-dev/managed-contract/tool",
        &["fast.managed-package-contract"],
    ),
    (
        "target/acacia-dev/managed-native-ffi",
        &["fast.managed-native-ffi"],
    ),
    (
        "target/acacia-dev/managed-network-ffi",
        &["net.managed-native-ffi"],
    ),
    ("target/coverage", &["quality.coverage-floor"]),
    (
        "target/acacia-dev/backend-conformance-cli",
        &["dogfood.backend-conformance", "net.impairment"],
    ),
    (
        "target/acacia-video/packed-lifecycle-cli",
        &["video.packed-lifecycle"],
    ),
    (
        "target/acacia-dev/audio-web-input-check",
        &["web.audio-input-state"],
    ),
    (
        "target/acacia-dev/audio-web-output-check",
        &["web.audio-output-state"],
    ),
];

/// Every producer and consumer of an explicitly owned tree, across all tiers.
/// Published fixture paths are derived from the fixture definitions, so a
/// renamed output cannot leave its consumers in the old folder group.
pub(super) fn consumed_folders<'a>(
    root: &Path,
    steps: &'a [CatalogStep],
) -> BTreeMap<&'a str, BTreeSet<String>> {
    let publications = FIXTURES.map(|fixture| {
        let folder = Path::new(fixture.published)
            .components()
            .take(3)
            .collect::<std::path::PathBuf>()
            .display()
            .to_string();
        (fixture.name, folder)
    });
    let folders = CONSUMED
        .iter()
        .copied()
        .chain(publications.iter().map(|(_, folder)| folder.as_str()))
        .chain(HIDDEN.iter().map(|(folder, _)| *folder));
    let mut users = BTreeMap::<&str, BTreeSet<String>>::new();
    for folder in folders {
        let producers = steps
            .iter()
            .filter(|step| {
                fixture(step).is_some_and(|fixture| {
                    publications
                        .iter()
                        .any(|(name, output)| *name == fixture.name && output == folder)
                }) || (folder == "target/acacia-dev/acceptance-wasm-bindgen/bin"
                    && fixture_folder(step) == Some(WASM_BINDGEN_BUILD))
            })
            .map(|step| step.id.as_str())
            .collect::<BTreeSet<_>>();
        for step in steps {
            let opaque = match folder {
                "target/acacia-dev/feature-coverage" => step.id.starts_with("feature-coverage."),
                _ => false,
            };
            if opaque
                || HIDDEN
                    .iter()
                    .any(|(path, ids)| *path == folder && ids.contains(&step.id.as_str()))
                || producers.contains(step.id.as_str())
                || step
                    .dependencies
                    .iter()
                    .any(|id| producers.contains(id.as_str()))
                || mentions(root, step, folder)
            {
                users.entry(&step.id).or_default().insert(folder.to_owned());
            }
        }
    }
    users
}
