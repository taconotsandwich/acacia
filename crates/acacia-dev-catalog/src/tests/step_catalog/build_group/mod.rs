use std::collections::{BTreeMap, BTreeSet};

mod folder_consumers;
mod published_readers;

use super::*;
use crate::cargo_inventory::{InventoryKind, InventoryPackage};
use crate::step_catalog::tests::{catalog_step, fixture_target, owned};

const ROOT: &str = "/workspace";

/// Package `fixture`, whose default feature enables `extra`, with a library,
/// an integration test `suite` and an optional dependency `helper`; and
/// package `other`, alike without features.
fn inventory() -> CargoInventory {
    let package = |features: &[(&str, &[&str])]| {
        let mut library = fixture_target("fixture", "lib", InventoryKind::Library);
        library.doctest = true;
        InventoryPackage {
            features: features
                .iter()
                .map(|(name, members)| ((*name).to_owned(), owned(members)))
                .collect(),
            dependency_features: BTreeMap::from([("helper".to_owned(), true)]),
            dependency_available_features: BTreeMap::from([(
                "helper".to_owned(),
                BTreeSet::from(["fast".to_owned()]),
            )]),
            targets: vec![
                library,
                fixture_target("suite", "test", InventoryKind::IntegrationTest),
            ],
        }
    };
    CargoInventory {
        packages: BTreeMap::from([
            (
                "fixture".to_owned(),
                package(&[
                    ("default", &["extra"]),
                    ("extra", &[]),
                    ("helper", &["dep:helper"]),
                    ("other", &[]),
                ]),
            ),
            ("other".to_owned(), package(&[])),
        ]),
    }
}

fn step(id: &str, command: &[&str]) -> CatalogStep {
    catalog_step(id, None, command)
}

fn with_env(mut step: CatalogStep, name: &str, value: EnvValue) -> CatalogStep {
    step.env.insert(name.to_owned(), value);
    step
}

fn unsetting(mut step: CatalogStep, name: &str) -> CatalogStep {
    step.unset.push(name.to_owned());
    step
}

fn literal(value: &str) -> EnvValue {
    EnvValue::Literal(value.to_owned())
}

/// Each step's group, `None` for a step without one, under the runner
/// environment `ambient`.
fn groups_in(ambient: &[(&str, &str)], steps: &[CatalogStep]) -> Vec<Option<String>> {
    let ambient = ambient
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect::<BTreeMap<_, _>>();
    let groups = build_groups(Path::new(ROOT), &inventory(), steps, &|name| {
        ambient.get(name).cloned()
    });
    steps
        .iter()
        .map(|step| {
            groups
                .iter()
                .find(|group| group.id == step.id)
                .and_then(|group| group.group.clone())
        })
        .collect()
}

fn groups(steps: &[CatalogStep]) -> Vec<Option<String>> {
    groups_in(&[], steps)
}

fn group(name: &str) -> Option<String> {
    Some(name.to_owned())
}

#[test]
fn steps_that_build_one_package_alike_share_a_group_whatever_they_run() {
    let steps = [
        step("a", &["cargo", "test", "-p", "fixture", "--lib"]),
        step(
            "b",
            &[
                "cargo", "test", "--locked", "-p", "fixture", "--test", "suite", "case", "--",
                "--exact",
            ],
        ),
        step(
            "c",
            &[
                "cargo",
                "nextest",
                "run",
                "--package=fixture",
                "--no-capture",
            ],
        ),
        step(
            "d",
            &["cargo", "test", "-p", "fixture", "--features", "extra"],
        ),
        with_env(
            step("e", &["cargo", "test", "-p", "fixture", "--doc"]),
            "ACACIA_REQUIRE_GPU",
            literal("1"),
        ),
    ];
    assert_eq!(groups(&steps), vec![group("fixture[default]"); 5]);
}

#[test]
fn features_target_folder_and_profile_each_make_another_group() {
    let steps = [
        step("plain", &["cargo", "test", "-p", "fixture"]),
        step(
            "bare",
            &["cargo", "test", "-p", "fixture", "--no-default-features"],
        ),
        step("all", &["cargo", "test", "-p", "fixture", "--all-features"]),
        step(
            "dependency",
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--features",
                "helper/fast",
            ],
        ),
        step("other", &["cargo", "test", "-p", "other"]),
        step(
            "wasm",
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--target",
                "wasm32-unknown-unknown",
            ],
        ),
        step(
            "folder",
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--target-dir",
                "target/elsewhere",
            ],
        ),
        with_env(
            step("folder-env", &["cargo", "test", "-p", "fixture", "--lib"]),
            "CARGO_TARGET_DIR",
            EnvValue::Workspace("target/elsewhere".to_owned()),
        ),
        step("release", &["cargo", "test", "-p", "fixture", "--release"]),
        step(
            "named",
            &["cargo", "test", "-p", "fixture", "--profile", "release"],
        ),
    ];
    assert_eq!(
        groups(&steps),
        [
            group("fixture[default]"),
            group("fixture[]"),
            group("fixture[default,helper,other]"),
            group("fixture[default,helper,helper/fast]"),
            group("other[]"),
            group("fixture[default] target=wasm32-unknown-unknown"),
            group("fixture[default] target-dir=target/elsewhere"),
            group("fixture[default] target-dir=target/elsewhere"),
            group("fixture[default] profile=release"),
            group("fixture[default] profile=release"),
        ]
    );
}

#[test]
fn a_group_names_only_what_its_steps_change_in_the_runner_environment() {
    let plain = step("plain", &["cargo", "test", "-p", "fixture"]);
    let host = unsetting(
        step("host", &["cargo", "test", "-p", "fixture", "--lib"]),
        "CARGO_BUILD_TARGET",
    );
    let incremental = with_env(
        step(
            "incremental",
            &["cargo", "test", "-p", "fixture", "--features", "other"],
        ),
        "CARGO_INCREMENTAL",
        literal("0"),
    );
    let steps = [plain, host, incremental];
    assert_eq!(
        groups(&steps),
        [
            group("fixture[default]"),
            group("fixture[default]"),
            group("fixture[default,other] CARGO_INCREMENTAL=0"),
        ]
    );
    assert_eq!(
        groups_in(
            &[
                ("CARGO_BUILD_TARGET", "x86_64-unknown-linux-gnu"),
                ("CARGO_INCREMENTAL", "0"),
                ("CARGO_TARGET_DIR", "/workspace/target"),
            ],
            &steps
        ),
        [
            group("fixture[default]"),
            group("fixture[default] target=<host>"),
            group("fixture[default,other]"),
        ]
    );
}

#[test]
fn steps_that_write_the_same_executables_differently_have_no_group() {
    let plain = step("plain", &["cargo", "test", "-p", "fixture"]);
    let rebuilt = with_env(
        step("rebuilt", &["cargo", "test", "-p", "fixture", "--lib"]),
        "RUSTFLAGS",
        literal("-Cdebug-assertions=off"),
    );
    let elsewhere = step("elsewhere", &["cargo", "test", "-p", "other"]);
    assert_eq!(
        groups(&[plain.clone(), rebuilt.clone(), elsewhere]),
        [None, None, group("other[]")]
    );
    // Under a runner that sets the same flags, the two build alike.
    assert_eq!(
        groups_in(
            &[("RUSTFLAGS", "-Cdebug-assertions=off")],
            &[plain, rebuilt]
        ),
        vec![group("fixture[default]"); 2]
    );
}

#[test]
fn a_step_whose_build_the_catalog_cannot_read_has_no_group() {
    let steps = [
        step("build", &["cargo", "build", "-p", "fixture"]),
        step("script", &["dotnet", "test", "fixture.csproj"]),
        step("two", &["cargo", "test", "-p", "fixture", "-p", "other"]),
        step("missing", &["cargo", "test", "-p", "missing"]),
        with_env(
            step("home", &["cargo", "test", "-p", "other", "--lib"]),
            "CARGO_HOME",
            literal("/elsewhere"),
        ),
        unsetting(
            step("wrapped", &["cargo", "test", "-p", "other", "--tests"]),
            "RUSTC_WRAPPER",
        ),
    ];
    assert_eq!(groups(&steps), [None, None, None, None, None, None]);
}

#[test]
fn a_step_lists_what_it_builds_under_the_variables_that_bear_on_it() {
    let mut runs = with_env(
        unsetting(
            step(
                "runs",
                &[
                    "cargo",
                    "nextest",
                    "run",
                    "--locked",
                    "-p",
                    "fixture",
                    "--features",
                    "extra",
                    "--test",
                    "suite",
                    "--release",
                    "--no-capture",
                    "-j",
                    "4",
                    "--",
                    "case",
                ],
            ),
            "CARGO_BUILD_TARGET",
        ),
        "CARGO_TARGET_DIR",
        EnvValue::Workspace("target/elsewhere".to_owned()),
    );
    runs.env
        .insert("ACACIA_REQUIRE_GPU".to_owned(), literal("1"));
    runs.unset.push("DISPLAY".to_owned());
    let doc = step("doc", &["cargo", "test", "-p", "other", "--doc"]);
    let groups = build_groups(Path::new(ROOT), &inventory(), &[runs, doc], &|_| None);
    assert_eq!(
        groups,
        [
            StepGroup {
                reads: Vec::new(),
                id: "runs".to_owned(),
                group: group("fixture[default] target-dir=target/elsewhere profile=release"),
                list: Some(owned(&[
                    "env",
                    "-u",
                    "CARGO_BUILD_TARGET",
                    "CARGO_TARGET_DIR=/workspace/target/elsewhere",
                    "cargo",
                    "test",
                    "--package",
                    "fixture",
                    "--features",
                    "extra",
                    "--test",
                    "suite",
                    "--release",
                    "--locked",
                    "--no-run",
                    "--message-format=json-render-diagnostics",
                ])),
                folders: vec![],
            },
            StepGroup {
                reads: Vec::new(),
                id: "doc".to_owned(),
                group: group("other[]"),
                list: None,
                folders: vec![],
            },
        ]
    );
}

#[test]
fn steps_that_alone_build_in_a_folder_under_acacia_dev_free_it_together() {
    let fixture = |id: &str, name: &str| {
        step(
            id,
            &[
                "cargo",
                "run",
                "-p",
                "acacia-dev-fixtures",
                "--",
                "fixture",
                name,
            ],
        )
    };
    let own = |id: &str, folder: &str| {
        with_env(
            step(id, &["cargo", "test", "-p", "other", "--lib"]),
            "CARGO_TARGET_DIR",
            EnvValue::Workspace(folder.to_owned()),
        )
    };
    let reader = |id: &str, path: &str| {
        with_env(
            step(id, &["cargo", "test", "-p", "fixture", "--lib"]),
            "ACACIA_TOOL_PATH",
            EnvValue::Workspace(path.to_owned()),
        )
    };
    let steps = [
        fixture("import", "import-worker"),
        fixture("cli", "acacia-cli"),
        step(
            "bindgen",
            &[
                "cargo",
                "run",
                "-p",
                "acacia-dev-fixtures",
                "--",
                "acceptance-wasm-bindgen",
            ],
        ),
        own("tools", "target/acacia-dev/tools"),
        step(
            "tools-too",
            &[
                "cargo",
                "test",
                "-p",
                "other",
                "--target-dir",
                "target/acacia-dev/tools",
            ],
        ),
        own("shared", "target/acacia-dev/shared"),
        reader("reader", "target/acacia-dev/shared/debug/tool"),
        own("elsewhere", "target/elsewhere"),
        fixture("unknown", "no-such-fixture"),
    ];
    let groups = build_groups(Path::new(ROOT), &inventory(), &steps, &|_| None);
    for group in &groups {
        if ["tools", "tools-too"].contains(&group.id.as_str()) {
            assert!(
                group.list.is_none(),
                "{} would rebuild a freed folder",
                group.id
            );
        }
    }
    let folders = groups
        .into_iter()
        .map(|group| (group.id, group.folders))
        .collect::<Vec<_>>();
    let folder = |path: &str| vec![format!("{ROOT}/target/acacia-dev/{path}")];
    assert_eq!(
        folders,
        [
            (
                "import".to_owned(),
                vec![
                    format!("{ROOT}/target/acacia-dev/fixtures"),
                    format!("{ROOT}/target/acacia-dev/import-fixture-worker")
                ]
            ),
            (
                "cli".to_owned(),
                vec![
                    format!("{ROOT}/target/acacia-dev/acceptance-cli"),
                    format!("{ROOT}/target/acacia-dev/fixtures")
                ]
            ),
            (
                "bindgen".to_owned(),
                vec![
                    format!("{ROOT}/target/acacia-dev/acceptance-wasm-bindgen/bin"),
                    format!("{ROOT}/target/acacia-dev/acceptance-wasm-bindgen/build")
                ]
            ),
            ("tools".to_owned(), folder("tools")),
            ("tools-too".to_owned(), folder("tools")),
            ("shared".to_owned(), vec![]),
            ("reader".to_owned(), vec![]),
            ("elsewhere".to_owned(), vec![]),
        ]
    );
}

/// A step names what it reads in its command or environment, which the
/// catalog checks; what the code of a test or tool reads is checked here.
#[test]
fn no_code_reads_a_folder_the_catalog_frees() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let steps = catalog_steps(&root).unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    let groups = build_groups(&root, &inventory, &steps, &|_| None);
    folder_consumers::assert_workspace_consumers(&root, &steps, &groups);
    let folders = groups
        .into_iter()
        .flat_map(|group| group.folders)
        // These compilation trees have no readers outside their builders.
        // Published outputs instead have explicit consumer memberships.
        .filter(|folder| {
            ["dev-tests", "fixtures", "acceptance-wasm-bindgen/build"]
                .iter()
                .any(|private| folder == &format!("{}/target/acacia-dev/{private}", root.display()))
        })
        .map(|folder| {
            Path::new(&folder)
                .strip_prefix(&root)
                .unwrap()
                .display()
                .to_string()
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(
        folders,
        BTreeSet::from([
            "target/acacia-dev/acceptance-wasm-bindgen/build".to_owned(),
            "target/acacia-dev/dev-tests".to_owned(),
            "target/acacia-dev/fixtures".to_owned(),
        ])
    );
    // The fixture crate defines the folders it builds in; the verify recipes
    // are the steps.
    let defined = [
        "crates/acacia-dev-fixtures/src/fixtures.rs",
        "crates/acacia-dev-fixtures/src/acceptance_artifacts.rs",
    ];
    let mut readers = Vec::new();
    let mut pending = [
        "crates",
        ".config",
        "containers",
        "samples",
        "dotnet",
        "justfile",
    ]
    .map(|path| root.join(path))
    .to_vec();
    while let Some(path) = pending.pop() {
        let relative = path.strip_prefix(&root).unwrap().display().to_string();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target")
                || relative == ".config/just/verify"
                || relative == "crates/acacia-dev-catalog/src/tests"
            {
                continue;
            }
            for entry in std::fs::read_dir(&path).unwrap() {
                pending.push(entry.unwrap().path());
            }
        } else if let Ok(text) = std::fs::read_to_string(&path) {
            for folder in &folders {
                if text.contains(folder.as_str()) && !defined.contains(&relative.as_str()) {
                    readers.push(format!("{relative}: {folder}"));
                }
            }
        }
    }
    assert!(readers.is_empty(), "{readers:#?}");
}
