use std::collections::BTreeSet;

use super::super::{CargoTestTarget, LibtestSuite};

#[path = "selection/command.rs"]
mod command;
pub(crate) use command::{
    cargo_command_selection, command_selection, custom_harness_command_selection,
    CargoCommandSelection, CargoSelectionCommand, CargoTargetSelector, CommandSelection,
};

pub(super) fn command_is_package_wide(cargo_args: &[&str]) -> bool {
    let boolean_selectors = [
        "--lib",
        "--doc",
        "--bins",
        "--tests",
        "--examples",
        "--benches",
        "--all-targets",
    ];
    !cargo_args.iter().any(|arg| {
        boolean_selectors.iter().any(|selector| {
            *arg == *selector
                || arg
                    .strip_prefix(selector)
                    .is_some_and(|tail| tail.starts_with('='))
        })
    }) && option_values(cargo_args, &["--bin", "--test", "--example", "--bench"]).is_empty()
}

pub(super) fn cargo_source_override_error(cargo_args: &[&str]) -> Option<String> {
    for option in ["--manifest-path", "--target", "--config", "--lockfile-path"] {
        if cargo_args.contains(&option) || !option_values(cargo_args, &[option]).is_empty() {
            return Some(format!(
                "libtest evidence does not model Cargo source or host override `{option}`"
            ));
        }
    }
    if cargo_args
        .iter()
        .any(|arg| *arg == "-C" || (arg.starts_with("-C") && arg.len() > 2))
    {
        return Some(
            "libtest evidence does not allow Cargo to change the workspace with `-C`".to_string(),
        );
    }
    for selector in ["--workspace", "--all", "--exclude"] {
        if cargo_args.contains(&selector) || !option_values(cargo_args, &[selector]).is_empty() {
            return Some(format!(
                "libtest evidence requires exact `--package` selection and cannot use `{selector}`"
            ));
        }
    }
    None
}

pub(super) fn exact_multi_suite_selection_error(
    cargo_args: &[&str],
    suites: &[LibtestSuite],
) -> Option<String> {
    if let Some(selector) = boolean_selector_with_value(cargo_args) {
        return Some(format!(
            "libtest target selector `{selector}` does not accept a value"
        ));
    }
    for selector in [
        "--bins",
        "--tests",
        "--example",
        "--examples",
        "--bench",
        "--benches",
        "--all-targets",
    ] {
        if cargo_args.contains(&selector) {
            return Some(format!(
                "libtest multi-suite evidence cannot use broad target selector `{selector}`"
            ));
        }
    }
    for selector in ["--example", "--bench"] {
        if !option_values(cargo_args, &[selector]).is_empty() {
            return Some(format!(
                "libtest multi-suite evidence cannot use target selector `{selector}`"
            ));
        }
    }

    let has_explicit_target = ["--lib", "--doc"]
        .into_iter()
        .any(|selector| cargo_args.contains(&selector))
        || !option_values(cargo_args, &["--bin", "--test"]).is_empty();
    if !has_explicit_target {
        return None;
    }

    let expected_lib = suites
        .iter()
        .any(|suite| suite.target == CargoTestTarget::Lib);
    if cargo_args.contains(&"--lib") != expected_lib {
        return Some(
            "libtest multi-suite library selector does not match exact suite identities"
                .to_string(),
        );
    }
    let expected_doc = suites
        .iter()
        .any(|suite| matches!(suite.target, CargoTestTarget::DocTests(_)));
    if cargo_args.contains(&"--doc") != expected_doc {
        return Some(
            "libtest multi-suite doc selector does not match exact suite identities".to_string(),
        );
    }
    for (option, expected) in [
        (
            "--bin",
            suites
                .iter()
                .filter_map(|suite| match suite.target {
                    CargoTestTarget::Bin(name) => Some(name),
                    _ => None,
                })
                .collect::<BTreeSet<_>>(),
        ),
        (
            "--test",
            suites
                .iter()
                .filter_map(|suite| match suite.target {
                    CargoTestTarget::IntegrationTest(name) => Some(name),
                    _ => None,
                })
                .collect::<BTreeSet<_>>(),
        ),
    ] {
        let observed = option_values(cargo_args, &[option]);
        let observed_set = observed.iter().copied().collect::<BTreeSet<_>>();
        if observed.len() != observed_set.len() || observed_set != expected {
            return Some(format!(
                "libtest multi-suite selector `{option}` names {observed_set:?}; expected exactly {expected:?}"
            ));
        }
    }
    None
}

pub(super) fn exact_single_target_selection_error(
    cargo_args: &[&str],
    target: CargoTestTarget,
) -> Option<String> {
    if let Some(selector) = boolean_selector_with_value(cargo_args) {
        return Some(format!(
            "libtest target selector `{selector}` does not accept a value"
        ));
    }
    for selector in [
        "--bins",
        "--tests",
        "--example",
        "--examples",
        "--bench",
        "--benches",
        "--all-targets",
    ] {
        if cargo_args.contains(&selector) {
            return Some(format!(
                "single-target libtest evidence cannot use broad target selector `{selector}`"
            ));
        }
    }
    for selector in ["--example", "--bench"] {
        if !option_values(cargo_args, &[selector]).is_empty() {
            return Some(format!(
                "single-target libtest evidence cannot use target selector `{selector}`"
            ));
        }
    }
    let expected_lib = target == CargoTestTarget::Lib;
    if cargo_args.contains(&"--lib") != expected_lib {
        return Some("single-target libtest library selector is not exact".to_string());
    }
    let expected_doc = matches!(target, CargoTestTarget::DocTests(_));
    if cargo_args.contains(&"--doc") != expected_doc {
        return Some("single-target libtest doc selector is not exact".to_string());
    }
    for (option, expected) in [
        (
            "--bin",
            match target {
                CargoTestTarget::Bin(name) => vec![name],
                _ => Vec::new(),
            },
        ),
        (
            "--test",
            match target {
                CargoTestTarget::IntegrationTest(name) => vec![name],
                _ => Vec::new(),
            },
        ),
    ] {
        let observed = option_values(cargo_args, &[option]);
        if observed != expected {
            return Some(format!(
                "single-target libtest selector `{option}` names {observed:?}; expected exactly {expected:?}"
            ));
        }
    }
    None
}

fn boolean_selector_with_value<'a>(args: &'a [&str]) -> Option<&'a str> {
    args.iter().copied().find(|arg| {
        [
            "--lib",
            "--bins",
            "--tests",
            "--examples",
            "--benches",
            "--all-targets",
            "--doc",
        ]
        .into_iter()
        .any(|selector| {
            arg.strip_prefix(selector)
                .is_some_and(|tail| tail.starts_with('='))
        })
    })
}

pub(super) fn has_option_value(args: &[&str], option: &str, expected: &str) -> bool {
    option_values(args, &[option]).contains(&expected)
}

pub(super) fn option_values<'a>(args: &'a [&str], options: &[&str]) -> Vec<&'a str> {
    let mut values = Vec::new();
    for (index, arg) in args.iter().copied().enumerate() {
        for option in options {
            if arg == *option {
                if let Some(value) = args.get(index + 1).copied() {
                    values.push(value);
                }
                continue;
            }
            if let Some(value) = arg
                .strip_prefix(option)
                .and_then(|suffix| suffix.strip_prefix('='))
            {
                values.push(value);
                continue;
            }
            if *option == "-p" {
                if let Some(value) = arg.strip_prefix("-p").filter(|value| !value.is_empty()) {
                    values.push(value.strip_prefix('=').unwrap_or(value));
                }
            }
        }
    }
    values
}

pub(super) fn args_before_harness<'a>(args: &'a [&str]) -> &'a [&'a str] {
    args.iter()
        .position(|arg| *arg == "--")
        .map_or(args, |index| &args[..index])
}

#[path = "selection/target_inventory.rs"]
mod target_inventory;
pub(crate) use target_inventory::{
    breadth_batch_assignments, enabled_features, target_selected_by, validate_cargo_test_catalog,
    CargoInventory, InventoryKind, InventoryPackage, InventoryTarget,
};
