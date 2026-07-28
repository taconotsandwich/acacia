use std::collections::BTreeSet;

use super::super::{CargoTestTarget, LibtestSuite};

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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum CargoTargetSelector<'a> {
    Lib,
    Doc,
    Bins,
    Tests,
    Examples,
    Benches,
    AllTargets,
    Bin(&'a str),
    IntegrationTest(&'a str),
    Example(&'a str),
    Bench(&'a str),
}

#[derive(Debug, Default)]
pub(super) struct CargoCommandSelection<'a> {
    pub(super) packages: Vec<&'a str>,
    pub(super) features: Vec<&'a str>,
    pub(super) targets: Vec<CargoTargetSelector<'a>>,
    pub(super) no_default_features: bool,
    pub(super) all_features: bool,
}

#[derive(Debug, Default)]
pub(super) struct CommandSelection<'a> {
    pub(super) cargo: CargoCommandSelection<'a>,
    pub(super) filter: Option<&'a str>,
    pub(super) exact: bool,
    pub(super) ignored_only: bool,
    pub(super) include_ignored: bool,
    pub(super) skips: Vec<&'a str>,
}

pub(super) fn command_selection<'a>(args: &'a [&'a str]) -> Result<CommandSelection<'a>, String> {
    let separators = args
        .iter()
        .enumerate()
        .filter_map(|(index, arg)| (*arg == "--").then_some(index))
        .collect::<Vec<_>>();
    if separators.len() > 1 {
        return Err("libtest command contains duplicate `--` separators".to_string());
    }
    let split = separators.first().copied().unwrap_or(args.len());
    let mut selection = CommandSelection::default();
    parse_selection_args(
        args.get(1..split).unwrap_or_default(),
        SelectionSide::Cargo,
        &mut selection,
    )?;
    if split < args.len() {
        parse_selection_args(&args[split + 1..], SelectionSide::Harness, &mut selection)?;
    }
    if selection.ignored_only && selection.include_ignored {
        return Err(
            "libtest command cannot combine `--ignored` and `--include-ignored`".to_string(),
        );
    }
    Ok(selection)
}

#[derive(Clone, Copy)]
enum SelectionSide {
    Cargo,
    Harness,
}

fn parse_selection_args<'a>(
    args: &'a [&'a str],
    side: SelectionSide,
    selection: &mut CommandSelection<'a>,
) -> Result<(), String> {
    const CARGO_VALUE_OPTIONS: &[&str] = &[
        "-p",
        "--package",
        "--bin",
        "--test",
        "--example",
        "--bench",
        "--features",
        "--target",
        "--target-dir",
        "--manifest-path",
        "--profile",
        "--jobs",
        "-j",
        "-F",
        "--exclude",
        "--config",
        "--color",
        "--message-format",
        "--lockfile-path",
        "-Z",
    ];
    const HARNESS_VALUE_OPTIONS: &[&str] =
        &["--test-threads", "--format", "--color", "--shuffle-seed"];
    let value_options = match side {
        SelectionSide::Cargo => CARGO_VALUE_OPTIONS,
        SelectionSide::Harness => HARNESS_VALUE_OPTIONS,
    };
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        if matches!(side, SelectionSide::Cargo) {
            if let Some((option, value)) = cargo_attached_value(arg) {
                record_cargo_value(&mut selection.cargo, option, value)?;
                index += 1;
                continue;
            }
            if CARGO_VALUE_OPTIONS.contains(&arg) {
                let Some(value) = args.get(index + 1).copied() else {
                    return Err(format!("libtest command option `{arg}` is missing a value"));
                };
                if value.is_empty() || value.starts_with('-') {
                    return Err(format!(
                        "libtest command option `{arg}` has an invalid value"
                    ));
                }
                record_cargo_value(&mut selection.cargo, arg, value)?;
                index += 2;
                continue;
            }
            if record_cargo_flag(&mut selection.cargo, arg)? {
                index += 1;
                continue;
            }
        }
        if matches!(side, SelectionSide::Harness)
            && (matches!(arg, "--bench" | "--exclude-should-panic")
                || arg.starts_with("--bench=")
                || arg.starts_with("--exclude-should-panic="))
        {
            return Err(format!(
                "libtest command uses unmodeled harness selection mode `{arg}`"
            ));
        }
        if matches!(side, SelectionSide::Harness)
            && (matches!(arg, "--logfile" | "-Z")
                || arg.starts_with("--logfile=")
                || (arg.starts_with("-Z") && arg.len() > 2))
        {
            return Err(format!(
                "libtest command uses unmodeled harness output mode `{arg}`"
            ));
        }
        if matches!(side, SelectionSide::Cargo)
            && (matches!(
                arg,
                "--exact" | "--ignored" | "--include-ignored" | "--skip"
            ) || arg.starts_with("--skip="))
        {
            return Err(format!(
                "libtest harness option `{arg}` must appear after `--`"
            ));
        }
        match arg {
            "--exact" => set_selection_flag(&mut selection.exact, "--exact")?,
            "--ignored" => set_selection_flag(&mut selection.ignored_only, "--ignored")?,
            "--include-ignored" => {
                set_selection_flag(&mut selection.include_ignored, "--include-ignored")?
            }
            "--skip" => {
                let Some(value) = args.get(index + 1).copied() else {
                    return Err("libtest command `--skip` is missing a value".to_string());
                };
                if value.is_empty() || value.starts_with('-') {
                    return Err("libtest command `--skip` has an invalid value".to_string());
                }
                record_skip(selection, value)?;
                index += 2;
                continue;
            }
            _ => {
                if let Some(value) = arg.strip_prefix("--skip=") {
                    if value.is_empty() {
                        return Err("libtest command `--skip` has an invalid value".to_string());
                    }
                    record_skip(selection, value)?;
                } else if value_options.contains(&arg) {
                    if args.get(index + 1).is_none() {
                        return Err(format!("libtest command option `{arg}` is missing a value"));
                    }
                    index += 2;
                    continue;
                } else if matches!(side, SelectionSide::Cargo) && arg.starts_with('-') {
                    return Err(format!(
                        "libtest command uses unparsed Cargo option `{arg}`"
                    ));
                } else if !arg.starts_with('-') && selection.filter.replace(arg).is_some() {
                    return Err(format!(
                        "libtest command contains duplicate positional filters including `{arg}`"
                    ));
                }
            }
        }
        index += 1;
    }
    Ok(())
}

fn cargo_attached_value(arg: &str) -> Option<(&str, &str)> {
    for option in [
        "--package",
        "--bin",
        "--test",
        "--example",
        "--bench",
        "--features",
        "--target",
        "--target-dir",
        "--manifest-path",
        "--profile",
        "--jobs",
        "--exclude",
        "--config",
        "--color",
        "--message-format",
        "--lockfile-path",
    ] {
        if let Some(value) = arg
            .strip_prefix(option)
            .and_then(|suffix| suffix.strip_prefix('='))
        {
            return Some((option, value));
        }
    }
    for option in ["-p", "-F", "-j", "-Z"] {
        if let Some(value) = arg.strip_prefix(option).filter(|value| !value.is_empty()) {
            return Some((option, value.strip_prefix('=').unwrap_or(value)));
        }
    }
    None
}

fn record_cargo_value<'a>(
    selection: &mut CargoCommandSelection<'a>,
    option: &str,
    value: &'a str,
) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!(
            "libtest command option `{option}` has an empty value"
        ));
    }
    match option {
        "-p" | "--package" => selection.packages.push(value),
        "-F" | "--features" => selection.features.push(value),
        "--bin" => selection.targets.push(CargoTargetSelector::Bin(value)),
        "--test" => selection
            .targets
            .push(CargoTargetSelector::IntegrationTest(value)),
        "--example" => selection.targets.push(CargoTargetSelector::Example(value)),
        "--bench" => selection.targets.push(CargoTargetSelector::Bench(value)),
        "--target" | "--target-dir" | "--manifest-path" | "--profile" | "--jobs" | "-j"
        | "--exclude" | "--config" | "--color" | "--message-format" | "--lockfile-path" | "-Z" => {}
        _ => {
            return Err(format!(
                "libtest command uses unparsed Cargo value option `{option}`"
            ))
        }
    }
    Ok(())
}

fn record_cargo_flag(selection: &mut CargoCommandSelection<'_>, arg: &str) -> Result<bool, String> {
    let target = match arg {
        "--lib" => Some(CargoTargetSelector::Lib),
        "--doc" => Some(CargoTargetSelector::Doc),
        "--bins" => Some(CargoTargetSelector::Bins),
        "--tests" => Some(CargoTargetSelector::Tests),
        "--examples" => Some(CargoTargetSelector::Examples),
        "--benches" => Some(CargoTargetSelector::Benches),
        "--all-targets" => Some(CargoTargetSelector::AllTargets),
        _ => None,
    };
    if let Some(target) = target {
        selection.targets.push(target);
        return Ok(true);
    }
    let flag = match arg {
        "--no-default-features" => &mut selection.no_default_features,
        "--all-features" => &mut selection.all_features,
        "--locked"
        | "--offline"
        | "--frozen"
        | "--release"
        | "--no-run"
        | "--no-fail-fast"
        | "--keep-going"
        | "--future-incompat-report"
        | "--ignore-rust-version"
        | "--quiet"
        | "-q"
        | "--verbose"
        | "-v"
        | "-vv" => return Ok(true),
        _ => return Ok(false),
    };
    if std::mem::replace(flag, true) {
        return Err(format!("libtest command duplicates Cargo flag `{arg}`"));
    }
    Ok(true)
}

fn set_selection_flag(field: &mut bool, flag: &str) -> Result<(), String> {
    if std::mem::replace(field, true) {
        Err(format!(
            "libtest command duplicates selection flag `{flag}`"
        ))
    } else {
        Ok(())
    }
}

fn record_skip<'a>(selection: &mut CommandSelection<'a>, value: &'a str) -> Result<(), String> {
    if selection.skips.contains(&value) {
        Err(format!("libtest command duplicates skip `{value}`"))
    } else {
        selection.skips.push(value);
        Ok(())
    }
}

pub(super) fn args_before_harness<'a>(args: &'a [&str]) -> &'a [&'a str] {
    args.iter()
        .position(|arg| *arg == "--")
        .map_or(args, |index| &args[..index])
}

#[path = "selection/target_inventory.rs"]
mod target_inventory;
pub(crate) use target_inventory::validate_cargo_test_catalog;
