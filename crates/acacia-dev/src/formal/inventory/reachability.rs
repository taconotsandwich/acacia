use acacia_validation::{ConfigurationIdentity, ConfigurationReachability};

use crate::verify::{
    cargo_command_selection, custom_harness_command_selection, enabled_features,
    target_selected_by, CargoInventory, CargoSelectionCommand, CommandSelection, EvidencePolicy,
    InventoryKind, InventoryPackage, InventoryTarget, Step,
};

use super::target_class;

pub(super) fn feature_configurations(
    steps: &[Step],
    targets: &CargoInventory,
) -> Result<Vec<ConfigurationReachability>, String> {
    let mut configurations = Vec::new();
    for (package_name, package) in &targets.packages {
        for target in &package.targets {
            let reachable = steps
                .iter()
                .any(|step| step_reaches_target(step, package_name, package, target));
            if !target.required_features.is_empty() {
                let required = target
                    .required_features
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("+");
                configurations.push(configuration(
                    package_name,
                    target,
                    format!("required={required}"),
                    reachable,
                )?);
            }
            if let Some(predicate) = target.source_feature_gate.as_ref().filter(|predicate| {
                !predicate.is_implied_by_required_features(&target.required_features)
            }) {
                configurations.push(configuration(
                    package_name,
                    target,
                    format!("source={}", predicate.canonical()),
                    reachable,
                )?);
            }
        }
    }
    Ok(configurations)
}

fn configuration(
    package_name: &str,
    target: &InventoryTarget,
    feature_set: String,
    reachable: bool,
) -> Result<ConfigurationReachability, String> {
    let identity = ConfigurationIdentity::new(
        package_name,
        format!(
            "{}:{}:{}",
            target_class(&target.kind),
            target.target_kind,
            target.name
        ),
        feature_set,
    )
    .map_err(|error| error.to_string())?;
    Ok(ConfigurationReachability::new(identity, reachable))
}

fn step_reaches_target(
    step: &Step,
    package_name: &str,
    package: &InventoryPackage,
    target: &InventoryTarget,
) -> bool {
    if step.program != "cargo" {
        return false;
    }
    let args = step.args.as_slice();
    let Some(command) = args.first().and_then(|command| selection_command(command)) else {
        return false;
    };
    if has_source_override(args) {
        return false;
    }
    let selection = if command == CargoSelectionCommand::Test
        && policy_uses_custom_harness(&step.evidence_policy)
    {
        custom_harness_command_selection(args)
    } else {
        cargo_command_selection(command, args)
    };
    let Ok(selection) = selection else {
        return false;
    };
    exact_package(&selection).is_some_and(|selected| selected == package_name)
        && selection_reaches_target(command, &selection, target)
        && enabled_features(package_name, package, &selection.cargo)
            .is_ok_and(|active| target.feature_configuration_matches(&active))
}

fn policy_uses_custom_harness(policy: &EvidencePolicy) -> bool {
    match policy {
        EvidencePolicy::AcceptanceArtifact(_) => true,
        EvidencePolicy::RequiredCapability(required) => {
            policy_uses_custom_harness(&required.oracle)
        }
        EvidencePolicy::MaintenanceCommand
        | EvidencePolicy::CompileOnly
        | EvidencePolicy::LibtestTarget(_)
        | EvidencePolicy::DotnetTestTarget(_)
        | EvidencePolicy::AcceptanceCatalog(_)
        | EvidencePolicy::ArtifactInspection(_) => false,
    }
}

pub(crate) fn exact_cargo_package(args: &[&str]) -> Result<Option<String>, String> {
    let args = cargo_args(args);
    if has_inexact_package_scope(args) {
        return Err(
            "Cargo coverage attribution rejects workspace or exclusion selection".to_owned(),
        );
    }
    if has_source_override(args) {
        return Err("Cargo coverage attribution rejects source or lockfile overrides".to_owned());
    }
    let Some(command) = args.first().and_then(|command| selection_command(command)) else {
        return Err("Cargo coverage attribution requires a modeled subcommand".to_owned());
    };
    let selection = cargo_command_selection(command, args)?;
    match exact_package(&selection) {
        Some(package) => Ok(Some(package.to_owned())),
        None if selection.cargo.packages.is_empty() => Ok(None),
        None => Err(format!(
            "Cargo coverage attribution requires one exact package, found {:?}",
            selection.cargo.packages
        )),
    }
}

fn selection_command(command: &str) -> Option<CargoSelectionCommand> {
    match command {
        "test" => Some(CargoSelectionCommand::Test),
        "check" => Some(CargoSelectionCommand::Check),
        "build" => Some(CargoSelectionCommand::Build),
        "clippy" => Some(CargoSelectionCommand::Clippy),
        _ => None,
    }
}

fn exact_package<'a>(selection: &'a CommandSelection<'a>) -> Option<&'a str> {
    let [package] = selection.cargo.packages.as_slice() else {
        return None;
    };
    Some(package)
}

fn selection_reaches_target(
    command: CargoSelectionCommand,
    selection: &CommandSelection<'_>,
    target: &InventoryTarget,
) -> bool {
    if selection.cargo.targets.is_empty() {
        return match command {
            CargoSelectionCommand::Test => target.tested_by_default && cargo_selectable(target),
            CargoSelectionCommand::Check
            | CargoSelectionCommand::Build
            | CargoSelectionCommand::Clippy => {
                matches!(target.kind, InventoryKind::Library | InventoryKind::Binary)
            }
        };
    }
    selection
        .cargo
        .targets
        .iter()
        .any(|selector| target_selected_by(selector, target))
}

fn cargo_selectable(target: &InventoryTarget) -> bool {
    !matches!(
        target.kind,
        InventoryKind::CustomBuild | InventoryKind::Unsupported(_)
    )
}

fn has_inexact_package_scope(args: &[&str]) -> bool {
    args.iter().any(|argument| {
        ["--workspace", "--all", "--exclude"].iter().any(|option| {
            *argument == *option
                || argument
                    .strip_prefix(option)
                    .is_some_and(|tail| tail.starts_with('='))
        })
    })
}

fn has_source_override(args: &[&str]) -> bool {
    args.iter().any(|argument| {
        ["--manifest-path", "--config", "--lockfile-path"]
            .iter()
            .any(|option| {
                *argument == *option
                    || argument
                        .strip_prefix(option)
                        .is_some_and(|tail| tail.starts_with('='))
            })
            || *argument == "-Z"
            || (argument.starts_with("-Z") && argument.len() > 2)
    })
}

pub(super) fn cargo_args<'a>(args: &'a [&'a str]) -> &'a [&'a str] {
    let end = args
        .iter()
        .position(|arg| *arg == "--")
        .unwrap_or(args.len());
    &args[..end]
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn target(kind: InventoryKind) -> InventoryTarget {
        let uses_libtest_harness = !matches!(
            &kind,
            InventoryKind::CustomHarness
                | InventoryKind::CustomBuild
                | InventoryKind::Unsupported(_)
        );
        InventoryTarget {
            name: "fixture-target".to_owned(),
            target_kind: match &kind {
                InventoryKind::Library => "lib",
                InventoryKind::Binary => "bin",
                InventoryKind::IntegrationTest | InventoryKind::CustomHarness => "test",
                InventoryKind::Example => "example",
                InventoryKind::Bench => "bench",
                InventoryKind::CustomBuild => "custom-build",
                InventoryKind::Unsupported(_) => "unsupported",
            }
            .to_owned(),
            kind,
            required_features: BTreeSet::from(["gated".to_owned()]),
            source_feature_gate: None,
            tested_by_default: true,
            benched_by_default: false,
            uses_libtest_harness,
            doctest: true,
        }
    }

    fn package(target: InventoryTarget) -> InventoryPackage {
        InventoryPackage {
            features: BTreeMap::from([
                ("default".to_owned(), vec!["gated".to_owned()]),
                ("gated".to_owned(), Vec::new()),
                (
                    "optional-dep".to_owned(),
                    vec!["dep:optional-dep".to_owned()],
                ),
            ]),
            dependency_features: BTreeMap::from([("optional-dep".to_owned(), true)]),
            dependency_available_features: BTreeMap::from([(
                "optional-dep".to_owned(),
                BTreeSet::from(["feature".to_owned()]),
            )]),
            targets: vec![target],
        }
    }

    #[test]
    fn invalid_foreign_feature_scope_cannot_claim_default_reachability() {
        let package = package(target(InventoryKind::Binary));
        let first = cargo_command_selection(
            CargoSelectionCommand::Check,
            &["check", "-p", "fixture", "--features", "missing/feature"],
        )
        .unwrap();
        assert!(enabled_features("fixture", &package, &first.cargo).is_err());
        let second = cargo_command_selection(
            CargoSelectionCommand::Check,
            &[
                "check",
                "-p",
                "fixture",
                "--all-features",
                "--features",
                "missing/feature",
            ],
        )
        .unwrap();
        assert!(enabled_features("fixture", &package, &second.cargo).is_err());
    }

    #[test]
    fn dependency_scoped_cli_features_are_unreachable_without_dependency_metadata() {
        let mut package = package(target(InventoryKind::Binary));
        package.dependency_features.clear();
        package.dependency_available_features.clear();
        for args in [
            ["check", "-p", "fixture", "-Foptional-dep/feature"],
            ["check", "-p", "fixture", "-Foptional-dep?/feature"],
        ] {
            let selection = cargo_command_selection(CargoSelectionCommand::Check, &args).unwrap();
            assert!(enabled_features("fixture", &package, &selection.cargo).is_err());
        }
    }

    #[test]
    fn cargo_tests_share_exact_metadata_selector_semantics() {
        let mut binary = target(InventoryKind::Binary);
        binary.tested_by_default = false;
        let tests = cargo_command_selection(
            CargoSelectionCommand::Test,
            &["test", "-p", "fixture", "--tests"],
        )
        .unwrap();
        assert!(!selection_reaches_target(
            CargoSelectionCommand::Test,
            &tests,
            &binary
        ));

        let mut benchmark = target(InventoryKind::Bench);
        benchmark.benched_by_default = true;
        for selection in [
            cargo_command_selection(
                CargoSelectionCommand::Test,
                &["test", "-p", "fixture", "--bench", "fixture-target"],
            ),
            cargo_command_selection(
                CargoSelectionCommand::Test,
                &["test", "-p", "fixture", "--benches"],
            ),
        ] {
            assert!(selection_reaches_target(
                CargoSelectionCommand::Test,
                &selection.unwrap(),
                &benchmark
            ));
        }

        let mut example = target(InventoryKind::Example);
        example.tested_by_default = true;
        assert!(selection_reaches_target(
            CargoSelectionCommand::Test,
            &tests,
            &example
        ));
    }

    #[test]
    fn doctest_selection_requires_live_doctest_metadata() {
        let mut library = target(InventoryKind::Library);
        library.doctest = false;
        let selection = cargo_command_selection(
            CargoSelectionCommand::Test,
            &["test", "-p", "fixture", "--doc"],
        )
        .unwrap();
        assert!(!selection_reaches_target(
            CargoSelectionCommand::Test,
            &selection,
            &library
        ));
    }

    #[test]
    fn exact_package_rejects_manifest_and_configuration_overrides() {
        assert!(exact_cargo_package(&[
            "check",
            "-p",
            "fixture",
            "--manifest-path",
            "other/Cargo.toml"
        ])
        .is_err());
        assert!(
            exact_cargo_package(&["check", "-p", "fixture", "--config", "build.jobs=1"]).is_err()
        );
    }

    #[test]
    fn command_specific_grammar_rejects_wrong_and_unknown_options() {
        let target = target(InventoryKind::Binary);
        let package = package(target.clone());
        for (id, args) in [
            (
                "fixture.invalid-option",
                vec![
                    "check",
                    "-p",
                    "fixture",
                    "--features",
                    "gated",
                    "--not-a-cargo-option",
                ],
            ),
            (
                "fixture.test-only-build-option",
                vec!["build", "-p", "fixture", "--features", "gated", "--no-run"],
            ),
        ] {
            let step = Step::command(id, "fixture invalid command", "cargo", args);
            assert!(!step_reaches_target(&step, "fixture", &package, &target));
        }

        let clippy = Step::command(
            "fixture.clippy",
            "fixture clippy",
            "cargo",
            vec!["clippy", "--no-deps", "-p", "fixture", "--all-targets"],
        );
        assert!(step_reaches_target(&clippy, "fixture", &package, &target));
    }

    #[test]
    fn malformed_harness_arguments_cannot_claim_feature_reachability() {
        let target = target(InventoryKind::IntegrationTest);
        let package = package(target.clone());
        let step = Step::command(
            "fixture.invalid-harness",
            "fixture invalid harness",
            "cargo",
            vec![
                "test",
                "-p",
                "fixture",
                "--features",
                "gated",
                "--test",
                "fixture-target",
                "--",
                "--not-a-libtest-option",
            ],
        );

        assert!(!step_reaches_target(&step, "fixture", &package, &target));
    }

    #[test]
    fn live_source_feature_configurations_are_distinct_and_canonical() {
        let inventory =
            CargoInventory::workspace(&crate::workspace_root().unwrap()).expect("live inventory");
        let configurations = feature_configurations(&[], &inventory).unwrap();
        let source = configurations
            .iter()
            .filter(|configuration| {
                configuration
                    .identity()
                    .configuration()
                    .starts_with("source=")
            })
            .collect::<Vec<_>>();
        assert_eq!(
            source.len(),
            20,
            "35 feature-gated roots minus 15 source predicates implied by Cargo required-features"
        );
        for (package, target, label) in [
            (
                "acacia-tilemap",
                "integration-test:test:headless_asset_server",
                "source=all(+physics-2d,-render)",
            ),
            (
                "acacia-model-import",
                "integration-test:test:static_emit",
                "source=all(+mesh,-animation)",
            ),
        ] {
            assert!(source.iter().any(|configuration| {
                let identity = configuration.identity();
                identity.package() == package
                    && identity.target() == target
                    && identity.configuration() == label
            }));
        }
        assert!(!source.iter().any(|configuration| {
            let identity = configuration.identity();
            identity.package() == "acacia-shader"
                && identity.target().ends_with(":shader_phase_gate")
        }));
    }

    #[test]
    fn live_inverse_source_gate_controls_formal_reachability() {
        let inventory =
            CargoInventory::workspace(&crate::workspace_root().unwrap()).expect("live inventory");
        let package = &inventory.packages["acacia-tilemap"];
        let target = package
            .targets
            .iter()
            .find(|target| target.name == "headless_asset_server")
            .expect("headless tilemap suite");
        let reachable = Step::command(
            "fixture.tilemap-headless",
            "tilemap headless inverse",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "headless_asset_server",
                "--no-default-features",
                "--features",
                "physics-2d",
            ],
        );
        assert!(step_reaches_target(
            &reachable,
            "acacia-tilemap",
            package,
            target
        ));

        let default_render = Step::command(
            "fixture.tilemap-default-render",
            "tilemap default render",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "headless_asset_server",
                "--features",
                "physics-2d",
            ],
        );
        assert!(!step_reaches_target(
            &default_render,
            "acacia-tilemap",
            package,
            target
        ));
    }
}
