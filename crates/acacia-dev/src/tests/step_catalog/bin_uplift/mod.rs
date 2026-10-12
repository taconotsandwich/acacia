//! A step whose tests run a package's binary shares a lane with every step
//! that builds that binary into the same folder another way, so `--jobs`
//! never replaces the executable under a running test.

use std::collections::BTreeSet;
use std::path::Path;

use super::*;
use crate::cargo_selection::{
    cargo_command_selection, command_selection, custom_harness_command_selection,
    CargoCommandSelection, CargoSelectionCommand, CargoTargetSelector, ExecutingTarget,
};
use crate::step_catalog::{cargo_tests, CargoTest};

#[path = "source.rs"]
mod source;

/// Where a cargo call leaves a package's binaries: Cargo copies or links each
/// bin to `<target folder>/<target?>/<profile>/<bin>` on every call, so a call
/// that builds the bin another way replaces the executable that a running
/// integration test reaches through `CARGO_BIN_EXE_<bin>`.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct BinFolder {
    package: String,
    target_dir: Option<String>,
    target: Option<String>,
    profile: String,
}

/// How a cargo call builds a package's binaries: the features it enables and
/// the environment it sets or removes. Two calls that differ in it leave
/// different executables in the same folder; on Linux, Cargo leaves an
/// identical one in place.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct BinBuild {
    features: BTreeSet<String>,
    env: Vec<String>,
}

/// A step that builds a package's binaries: where they go and how.
struct BinStep<'a> {
    step: &'a CatalogStep,
    folder: BinFolder,
    build: BinBuild,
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

fn bin_step<'a>(
    inventory: &CargoInventory,
    step: &'a CatalogStep,
    cargo: &CargoCommandSelection<'_>,
) -> Result<Option<BinStep<'a>>, String> {
    let [package] = cargo.packages.as_slice() else {
        return Ok(None);
    };
    let Some(manifest) = inventory.packages.get(*package) else {
        return Ok(None);
    };
    let features = crate::cargo_selection::enabled_features(package, manifest, cargo)
        .map_err(|error| format!("{}: {error}", step.id))?;
    let env = |name: &str| match step.env.get(name) {
        Some(EnvValue::Literal(value) | EnvValue::Workspace(value)) => Some(value.clone()),
        None => None,
    };
    let unset = |name: &str| step.unset.iter().any(|removed| removed == name);
    let target_dir = cargo
        .target_dir
        .map(str::to_owned)
        .or_else(|| env("CARGO_TARGET_DIR"))
        .map(|folder| folder.trim_end_matches('/').to_owned())
        .filter(|folder| folder != "target");
    let target = cargo.target.map(str::to_owned).or_else(|| {
        if unset("CARGO_BUILD_TARGET") {
            None
        } else {
            env("CARGO_BUILD_TARGET")
        }
    });
    let profile = if cargo.release {
        "release"
    } else {
        cargo.profile.unwrap_or("dev")
    };
    let build_env = step
        .env
        .iter()
        .filter(|(name, _)| changes_build(name))
        .map(|(name, value)| format!("{name}={value:?}"))
        .chain(
            step.unset
                .iter()
                .filter(|name| changes_build(name))
                .map(|name| format!("-{name}")),
        )
        .collect::<Vec<_>>();
    Ok(Some(BinStep {
        step,
        folder: BinFolder {
            package: (*package).to_owned(),
            target_dir,
            target,
            profile: profile.to_owned(),
        },
        build: BinBuild {
            features,
            env: build_env,
        },
    }))
}

/// A test step that builds its package's binaries: Cargo builds every bin of
/// the package for an integration test or benchmark target, and copies it
/// beside the profile as `cargo build` does. The flag holds when one of those
/// targets also runs a bin, by `runs_own_bin`'s (package, target) pairs from
/// the sources that reach one through `CARGO_BIN_EXE_`.
fn test_bin_step<'a>(
    inventory: &CargoInventory,
    runs_own_bin: &BTreeSet<(String, String)>,
    step: &'a CatalogStep,
    test: &CargoTest,
) -> Result<Option<(BinStep<'a>, bool)>, String> {
    let mut builds = false;
    let mut executes = false;
    for target in &test.targets {
        if let ExecutingTarget::IntegrationTest(name)
        | ExecutingTarget::CustomHarness(name)
        | ExecutingTarget::Bench(name) = target
        {
            builds = true;
            executes |= runs_own_bin.contains(&(test.package.clone(), name.clone()));
        }
    }
    if !builds {
        return Ok(None);
    }
    let args = step.args();
    let selection = if test.custom {
        custom_harness_command_selection(&args)
    } else {
        command_selection(&args)
    }
    .map_err(|error| format!("{}: {error}", step.id))?;
    Ok(bin_step(inventory, step, &selection.cargo)?.map(|found| (found, executes)))
}

/// A cargo step that builds a package's binaries without running its tests;
/// `None` for a step that builds no binary.
fn bin_builder<'a>(
    inventory: &CargoInventory,
    step: &'a CatalogStep,
) -> Result<Option<BinStep<'a>>, String> {
    if step.program() != "cargo" {
        return Ok(None);
    }
    let args = step.args();
    let builds = |targets: &[CargoTargetSelector<'_>],
                  also: fn(&CargoTargetSelector<'_>) -> bool| {
        targets.is_empty()
            || targets.iter().any(|target| {
                matches!(
                    target,
                    CargoTargetSelector::Bins
                        | CargoTargetSelector::Bin(_)
                        | CargoTargetSelector::AllTargets
                ) || also(target)
            })
    };
    let cargo = match args.first().copied() {
        Some("build") => {
            let cargo = cargo_command_selection(CargoSelectionCommand::Build, &args)
                .map_err(|error| format!("{}: {error}", step.id))?
                .cargo;
            if !builds(&cargo.targets, |_| false) {
                return Ok(None);
            }
            cargo
        }
        Some("run") => {
            let mut build = args
                .iter()
                .take_while(|&&arg| arg != "--")
                .copied()
                .collect::<Vec<_>>();
            build[0] = "build";
            cargo_command_selection(CargoSelectionCommand::Build, &build)
                .map_err(|error| format!("{}: {error}", step.id))?
                .cargo
        }
        Some("test") if args.contains(&"--no-run") => {
            let cargo = command_selection(&args)
                .map_err(|error| format!("{}: {error}", step.id))?
                .cargo;
            let integration = |target: &CargoTargetSelector<'_>| {
                matches!(
                    target,
                    CargoTargetSelector::Tests
                        | CargoTargetSelector::IntegrationTest(_)
                        | CargoTargetSelector::Benches
                        | CargoTargetSelector::Bench(_)
                )
            };
            if !builds(&cargo.targets, integration) {
                return Ok(None);
            }
            cargo
        }
        _ => return Ok(None),
    };
    bin_step(inventory, step, &cargo)
}

/// Each pair of steps that `--jobs` may run at once where one replaces a
/// binary while the other's tests run it: the same package and folder, a
/// different build, no shared resource, and neither runs alone.
fn unshared_bin_builds(
    inventory: &CargoInventory,
    runs_own_bin: &BTreeSet<(String, String)>,
    steps: &[CatalogStep],
) -> Vec<String> {
    let mut findings = Vec::new();
    let tests = match cargo_tests(inventory, steps) {
        Ok(tests) => tests,
        Err(errors) => return errors,
    };
    let mut executors = Vec::new();
    let mut builders = Vec::new();
    for step in steps.iter().filter(|step| !step.exclusive) {
        let found = match tests.get(step.id.as_str()) {
            Some(test) => test_bin_step(inventory, runs_own_bin, step, test).map(|found| {
                found.map(|(found, executes)| {
                    if executes {
                        executors.push(found.step.id.as_str());
                    }
                    found
                })
            }),
            None => bin_builder(inventory, step),
        };
        match found {
            Ok(Some(found)) => builders.push(found),
            Ok(None) => {}
            Err(error) => findings.push(error),
        }
    }
    for executor in builders
        .iter()
        .filter(|found| executors.contains(&found.step.id.as_str()))
    {
        for builder in &builders {
            let shared = builder
                .step
                .resources
                .iter()
                .any(|name| executor.step.resources.contains(name));
            if executor.step.id != builder.step.id
                && executor.folder == builder.folder
                && executor.build != builder.build
                && !shared
            {
                findings.push(format!(
                    "{} and {}: {}",
                    executor.step.id, builder.step.id, executor.folder.package
                ));
            }
        }
    }
    findings
}

/// The integration tests and benchmarks whose sources run one of their
/// package's binaries through `CARGO_BIN_EXE_<bin>`, as (package, target)
/// pairs. A target's sources are the module tree Cargo metadata roots it at,
/// so a `[[test]]` at any path, and a file several targets include, count for
/// each target that compiles them.
fn targets_running_own_bin(
    root: &Path,
    inventory: &CargoInventory,
) -> Result<BTreeSet<(String, String)>, String> {
    let mut found = BTreeSet::new();
    for (package, name, target_kind, file) in CargoInventory::workspace_target_sources(root)? {
        let Some(manifest) = inventory.packages.get(&package) else {
            continue;
        };
        let runs_tests = manifest.targets.iter().any(|target| {
            target.name == name
                && target.target_kind == target_kind
                && matches!(
                    target.kind,
                    InventoryKind::IntegrationTest
                        | InventoryKind::CustomHarness
                        | InventoryKind::Bench
                )
        });
        if !runs_tests {
            continue;
        }
        for file in source::module_files(&file)? {
            let text = std::fs::read_to_string(&file)
                .map_err(|error| format!("read {}: {error}", file.display()))?;
            let runs_bin = text.match_indices("CARGO_BIN_EXE_").any(|(at, prefix)| {
                let bin = text[at + prefix.len()..]
                    .split(|character: char| {
                        !(character.is_alphanumeric() || "-_".contains(character))
                    })
                    .next()
                    .unwrap_or_default();
                manifest
                    .targets
                    .iter()
                    .any(|target| target.kind == InventoryKind::Binary && target.name == bin)
            });
            if runs_bin {
                found.insert((package.clone(), name.clone()));
                break;
            }
        }
    }
    Ok(found)
}

#[test]
fn every_bin_a_running_test_executes_is_built_in_its_lane() {
    let root = crate::workspace_root().unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    let runs_own_bin = targets_running_own_bin(&root, &inventory).unwrap();
    assert!(
        runs_own_bin.contains(&("acacia-cli".to_owned(), "integration".to_owned())),
        "the CARGO_BIN_EXE_ scan found {runs_own_bin:?}"
    );
    let findings = unshared_bin_builds(&inventory, &runs_own_bin, &live_catalog_steps());
    assert!(
        findings.is_empty(),
        "steps that can replace a binary another step's tests run, with no shared `resource=`:\n{}",
        findings.join("\n")
    );
}

#[test]
fn a_step_that_replaces_a_binary_beside_its_running_tests_is_named() {
    let inventory = fixture_inventory(vec![
        fixture_target("app", "bin", InventoryKind::Binary),
        fixture_target("integration", "test", InventoryKind::IntegrationTest),
        fixture_target("other", "test", InventoryKind::IntegrationTest),
    ]);
    let runs_own_bin = BTreeSet::from([("fixture".to_owned(), "integration".to_owned())]);
    let tests = catalog_step(
        "fixture.tests",
        Some("libtest"),
        &["cargo", "test", "-p", "fixture", "--test", "integration"],
    );
    let run = catalog_step(
        "fixture.run",
        None,
        &[
            "cargo",
            "run",
            "-p",
            "fixture",
            "--bin",
            "app",
            "--features",
            "gated",
            "--",
            "--help",
        ],
    );
    let mut quiet = catalog_step("fixture.quiet", None, &["cargo", "build", "-p", "fixture"]);
    quiet.env.insert(
        "CARGO_PROFILE_DEV_DEBUG".to_owned(),
        EnvValue::Literal("0".to_owned()),
    );
    let other = catalog_step(
        "fixture.other",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "fixture",
            "--test",
            "other",
            "--features",
            "gated",
        ],
    );
    let other_same = catalog_step(
        "fixture.other-same",
        Some("libtest"),
        &["cargo", "test", "-p", "fixture", "--test", "other"],
    );
    let mut threads = catalog_step(
        "fixture.threads",
        None,
        &["cargo", "build", "-p", "fixture"],
    );
    threads.env.insert(
        "RUST_TEST_THREADS".to_owned(),
        EnvValue::Literal("1".to_owned()),
    );
    let elsewhere = [
        catalog_step("fixture.same", None, &["cargo", "build", "-p", "fixture"]),
        catalog_step(
            "fixture.release",
            None,
            &[
                "cargo",
                "build",
                "-p",
                "fixture",
                "--release",
                "--features",
                "gated",
            ],
        ),
        catalog_step(
            "fixture.own-folder",
            None,
            &[
                "cargo",
                "build",
                "-p",
                "fixture",
                "--features",
                "gated",
                "--target-dir",
                "target/own",
            ],
        ),
        catalog_step(
            "fixture.check",
            None,
            &["cargo", "check", "-p", "fixture", "--features", "gated"],
        ),
        catalog_step(
            "fixture.lib",
            None,
            &[
                "cargo",
                "build",
                "-p",
                "fixture",
                "--lib",
                "--features",
                "gated",
            ],
        ),
    ];
    let mut steps = vec![tests, run, quiet, other, other_same, threads];
    steps.extend(elsewhere);
    assert_eq!(
        unshared_bin_builds(&inventory, &runs_own_bin, &steps),
        [
            "fixture.tests and fixture.run: fixture",
            "fixture.tests and fixture.quiet: fixture",
            "fixture.tests and fixture.other: fixture"
        ]
    );
    assert!(unshared_bin_builds(&inventory, &BTreeSet::new(), &steps).is_empty());

    let mut lane = steps.clone();
    for step in &mut lane[..4] {
        step.resources = vec!["fixture-bin".to_owned()];
    }
    assert!(unshared_bin_builds(&inventory, &runs_own_bin, &lane).is_empty());

    let mut alone = steps.clone();
    alone[0].exclusive = true;
    assert!(unshared_bin_builds(&inventory, &runs_own_bin, &alone).is_empty());

    let mut builders_alone = steps;
    for step in &mut builders_alone[1..=3] {
        step.exclusive = true;
    }
    assert!(unshared_bin_builds(&inventory, &runs_own_bin, &builders_alone).is_empty());
}
