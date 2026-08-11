use std::collections::BTreeSet;

use super::{
    AcceptanceCatalog, ArtifactInspectionCommand, CargoTestTarget, LibtestOutcome, LibtestSuite,
    LibtestTarget,
};

mod selection;

use self::selection::{
    args_before_harness, cargo_source_override_error, command_is_package_wide,
    exact_multi_suite_selection_error, exact_single_target_selection_error, has_option_value,
    option_values,
};

pub(crate) use self::selection::{
    cargo_command_selection, command_selection, custom_harness_command_selection, enabled_features,
    target_selected_by, validate_cargo_test_catalog, CargoInventory, CargoSelectionCommand,
    CargoTargetSelector, CommandSelection, InventoryKind, InventoryPackage, InventoryTarget,
};

pub(crate) fn is_test_command(program: &str, args: &[&str]) -> bool {
    match program {
        "cargo" => cargo_command(args).is_some_and(|(command, _)| command == "test"),
        "dotnet" => args.first().copied() == Some("test"),
        _ => false,
    }
}

pub(super) fn is_compile_only_command(program: &str, args: &[&str]) -> bool {
    match program {
        "cargo" => match cargo_command(args) {
            Some(("build" | "check", _)) => true,
            Some(("test", command_args)) => args_before_harness(command_args).contains(&"--no-run"),
            _ => false,
        },
        "dotnet" => false,
        _ => false,
    }
}

pub(crate) fn no_op_mode_error(program: &str, args: &[&str]) -> Option<String> {
    let has_no_op_flag = args.iter().any(|arg| {
        matches!(
            *arg,
            "-h" | "--help" | "-V" | "--version" | "--list" | "--unit-graph" | "--build-plan"
        ) || arg.starts_with("-V")
            || arg.starts_with("--help=")
            || arg.starts_with("--version=")
    });
    let cargo_plan_only = program == "cargo"
        && (args.windows(2).any(|pair| pair == ["-Z", "help"]) || args.contains(&"-Zhelp"));
    let dotnet_no_op = program == "dotnet" && args.iter().any(|arg| dotnet_no_op_switch(arg));
    let help_command = args.first().is_some_and(|arg| *arg == "help")
        || (program == "cargo"
            && cargo_command(args).is_some_and(|(command, _)| command == "help"));
    (has_no_op_flag || cargo_plan_only || dotnet_no_op || help_command).then(|| {
        "verifier steps cannot qualify through help, version, list, plan, query, or information modes"
            .to_string()
    })
}

fn dotnet_no_op_switch(arg: &str) -> bool {
    let name = arg
        .trim_start_matches(['-', '/'])
        .split([':', '='])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "?" | "h"
            | "help"
            | "version"
            | "info"
            | "list"
            | "list-sdks"
            | "list-runtimes"
            | "list-tests"
            | "t"
            | "getproperty"
            | "getitem"
            | "gettargetresult"
            | "preprocess"
            | "pp"
            | "targets"
            | "ts"
            | "featureavailability"
            | "fa"
            | "question"
            | "q"
    )
}

pub(super) fn maintenance_command_error(program: &str, args: &[&str]) -> Option<String> {
    if is_test_command(program, args) {
        return Some("test commands cannot use maintenance-command evidence".to_string());
    }
    match program {
        "cargo" => match cargo_command(args).map(|(command, _)| command) {
            Some("fmt" | "clippy" | "run") => None,
            Some(command) => Some(format!(
                "Cargo subcommand `{command}` requires an explicit evidence policy"
            )),
            None => Some("Cargo maintenance command has no canonical subcommand".to_string()),
        },
        "dotnet" => match args.first().copied() {
            Some("tool") => None,
            Some(command) => Some(format!(
                "dotnet subcommand `{command}` requires an explicit evidence policy"
            )),
            None => Some("dotnet maintenance command has no canonical subcommand".to_string()),
        },
        _ => None,
    }
}

pub(super) fn artifact_inspection_configuration_error(
    program: &str,
    args: &[&str],
    command: &ArtifactInspectionCommand,
    produced_artifacts: usize,
    required_artifacts: usize,
) -> Option<String> {
    if program != command.program || args != command.args {
        return Some(format!(
            "artifact-inspection command {program} {args:?} does not match its bound oracle {} {:?}",
            command.program, command.args
        ));
    }
    let Some(artifact_count) = produced_artifacts.checked_add(required_artifacts) else {
        return Some("artifact-inspection workspace artifact count overflowed usize".to_string());
    };
    if artifact_count == 0 {
        return Some(
            "artifact-inspection evidence requires a declared workspace artifact".to_string(),
        );
    }
    match program {
        "cargo" => match args.first().copied() {
            Some("build") if produced_artifacts > 0 => None,
            Some("run") if artifact_count > 0 => None,
            Some("build") => Some(
                "Cargo artifact build evidence requires a declared produced artifact".to_string(),
            ),
            Some("run") => Some(
                "Cargo artifact inspection run requires a declared produced or input artifact"
                    .to_string(),
            ),
            Some(command) => Some(format!(
                "Cargo subcommand `{command}` cannot qualify artifact inspection"
            )),
            None => Some("Cargo artifact inspection has no canonical subcommand".to_string()),
        },
        "dotnet" => {
            if args.iter().any(|arg| {
                *arg == "--no-build"
                    || arg.starts_with("--no-build=")
                    || arg.eq_ignore_ascii_case("-p:VSTestNoBuild=true")
            }) {
                return Some(
                    "dotnet artifact inspection cannot execute stale code with --no-build"
                        .to_string(),
                );
            }
            match args.first().copied() {
                Some("build") if produced_artifacts > 0 => None,
                Some("run") if required_artifacts > 0 => None,
                Some("build") => Some(
                    "dotnet artifact build evidence requires a declared produced artifact"
                        .to_string(),
                ),
                Some("run") => Some(
                    "dotnet artifact inspection run requires a declared input artifact".to_string(),
                ),
                Some(command) => Some(format!(
                    "dotnet subcommand `{command}` cannot qualify artifact inspection"
                )),
                None => Some("dotnet artifact inspection has no canonical subcommand".to_string()),
            }
        }
        "grep"
            if matches!(args, ["-q", "-a", needle, path]
                if !needle.is_empty()
                    && !needle.starts_with('-')
                    && !path.is_empty()
                    && !path.starts_with('-'))
                && produced_artifacts == 0
                && required_artifacts == 1 =>
        {
            None
        }
        "grep" => Some(
            "grep artifact inspection requires `grep -q -a NEEDLE PATH` and one required artifact"
                .to_string(),
        ),
        _ => Some(format!(
            "program `{program}` is not a supported artifact inspection oracle"
        )),
    }
}

pub(super) fn acceptance_catalog_configuration_error(
    program: &str,
    args: &[&str],
    catalog: &AcceptanceCatalog,
    produced_artifacts: usize,
    required_artifacts: usize,
) -> Option<String> {
    if produced_artifacts != 0 || required_artifacts != catalog.paths.len() {
        return Some(format!(
            "complete acceptance catalog requires no produced artifacts and {} required artifacts; found {produced_artifacts} produced and {required_artifacts} required",
            catalog.paths.len()
        ));
    }
    let mut expected = vec!["run", "-p", "acacia-dev", "--", "acceptance-catalog"];
    expected.extend(catalog.paths.iter().copied());
    if program == "cargo" && args == expected {
        None
    } else {
        Some(format!(
            "complete acceptance catalog command must be cargo {expected:?}; found {program} {args:?}"
        ))
    }
}

pub(crate) fn cargo_command<'a>(args: &'a [&str]) -> Option<(&'a str, &'a [&'a str])> {
    let mut index = usize::from(
        args.first()
            .is_some_and(|arg| arg.starts_with('+') && arg.len() > 1),
    );
    while index < args.len() {
        let arg = args[index];
        if matches!(
            arg,
            "-v" | "--verbose" | "-q" | "--quiet" | "--frozen" | "--locked" | "--offline"
        ) {
            index += 1;
            continue;
        }
        if matches!(arg, "--color" | "--config" | "-Z" | "-C") {
            index = index.checked_add(2)?;
            continue;
        }
        if arg.starts_with("--color=")
            || arg.starts_with("--config=")
            || (arg.starts_with("-Z") && arg.len() > 2)
            || (arg.starts_with("-C") && arg.len() > 2)
        {
            index += 1;
            continue;
        }
        return Some((arg, args.get(index + 1..).unwrap_or_default()));
    }
    None
}

pub(super) fn libtest_configuration_error(
    program: &str,
    args: &[&str],
    target: &LibtestTarget,
) -> Option<String> {
    if program != "cargo" || args.first().copied() != Some("test") {
        return Some("libtest-target evidence requires a cargo test command".to_string());
    }
    if target.required_suites.is_empty() {
        return Some("libtest-target requires at least one exact suite identity".to_string());
    }
    if target.selection.filter.is_some_and(str::is_empty) {
        return Some("libtest selection filter must not be empty".to_string());
    }
    if target.selection.ignored_only && target.selection.include_ignored {
        return Some(
            "libtest selection cannot combine ignored-only and include-ignored".to_string(),
        );
    }
    let expected_packages = target.packages.iter().copied().collect::<BTreeSet<_>>();
    if expected_packages.is_empty()
        || expected_packages.contains("")
        || expected_packages.len() != target.packages.len()
    {
        return Some("libtest-target packages must be non-empty and unique".to_string());
    }
    if target.packages.len() > 1 {
        return Some(
            "multi-package libtest evidence is unsupported because Cargo human output does not identify each target's package"
                .to_string(),
        );
    }
    let cargo_args = args_before_harness(args);
    if cargo_args.contains(&"--no-run") || cargo_args.iter().any(|arg| arg.starts_with("--no-run="))
    {
        return Some(
            "executing libtest evidence cannot use Cargo `--no-run`; use compile-only evidence"
                .to_string(),
        );
    }
    let command_package_wide = command_is_package_wide(cargo_args);
    if target.selection.package_wide != command_package_wide {
        return Some(format!(
            "libtest package-wide policy is {}; Cargo package-wide selection is {command_package_wide}",
            target.selection.package_wide
        ));
    }
    if let Some(error) = cargo_source_override_error(cargo_args) {
        return Some(error);
    }
    let command_packages = option_values(cargo_args, &["-p", "--package"]);
    let command_package_set = command_packages.iter().copied().collect::<BTreeSet<_>>();
    if command_package_set != expected_packages
        || command_package_set.len() != command_packages.len()
    {
        return Some(format!(
            "libtest-target packages {expected_packages:?} do not exactly match cargo packages {command_package_set:?}"
        ));
    }
    let mut targets = BTreeSet::new();
    let mut suite_packages = BTreeSet::new();
    let mut expected_suite_totals = [None; 3];
    let mut applicable_suite_counts = [0usize; 3];
    for suite in &target.required_suites {
        if !expected_packages.contains(suite.package) {
            return Some(format!(
                "libtest suite names undeclared package `{}`",
                suite.package
            ));
        }
        suite_packages.insert(suite.package);
        if suite.target == CargoTestTarget::Default {
            return Some(
                "libtest suite requirements must name a concrete cargo target".to_string(),
            );
        }
        if matches!(
            suite.target,
            CargoTestTarget::Bin("")
                | CargoTestTarget::IntegrationTest("")
                | CargoTestTarget::DocTests("")
        ) {
            return Some("libtest suite target names must not be empty".to_string());
        }
        if !targets.insert((suite.package, suite.target.descriptor())) {
            return Some(format!(
                "libtest suite requirement duplicated {}:{}",
                suite.package,
                suite.target.descriptor()
            ));
        }
        for (index, (host, outcome)) in suite.expectations.values().into_iter().enumerate() {
            let Some(outcome) = outcome else {
                continue;
            };
            applicable_suite_counts[index] += 1;
            if let Some(error) = suite_name_ledger_error(suite, host, outcome) {
                return Some(error);
            }
            // The sentinel names behaviour that must be covered; the inventory
            // records what ran. A sentinel the inventory does not contain is
            // either a typo or a test that no longer exists, and the old arity
            // comparison could see neither.
            //
            // An empty host recording must reach execution so `--record` can
            // populate it for the first time. Qualification still requires the
            // sentinel to be observed passing before the step can succeed.
            if let Some(recorded) = outcome
                .passed_inventory
                .as_deref()
                .filter(|recorded| !recorded.is_empty())
            {
                let inventory = recorded.iter().map(String::as_str).collect::<BTreeSet<_>>();
                if let Some(missing) = outcome
                    .required_tests
                    .iter()
                    .find(|required| !inventory.contains(*required))
                {
                    return Some(format!(
                        "{host} libtest suite {} requires `{missing}`, which its recorded inventory does not list",
                        suite.target.descriptor()
                    ));
                }
            }
            if target.selection.include_ignored && !outcome.expected_ignored.is_empty() {
                return Some(format!(
                    "{host} include-ignored libtest suite {} cannot declare non-executing ignored tests",
                    suite.target.descriptor()
                ));
            }
            if target.selection.ignored_only && !outcome.expected_ignored.is_empty() {
                return Some(format!(
                    "{host} ignored-only libtest suite {} cannot declare selected tests as non-executing ignored tests",
                    suite.target.descriptor()
                ));
            }
            let executed = outcome.expected_executed();
            if let Some(filter) = target.selection.filter {
                if target.selection.exact {
                    if executed.is_some_and(|executed| executed > 0)
                        && (executed != Some(1) || outcome.required_tests.as_slice() != [filter])
                    {
                        return Some(format!(
                            "{host} exact-filtered libtest suite {} must execute exactly the required identity `{filter}`",
                            suite.target.descriptor()
                        ));
                    }
                } else if let Some(required) = outcome
                    .required_tests
                    .iter()
                    .find(|required| !required.contains(filter))
                {
                    return Some(format!(
                        "{host} libtest sentinel `{required}` cannot be selected by filter `{filter}`"
                    ));
                }
            }
            // A suite with no recording contributes no expectation. It fails at
            // run time, where the message can say which step to re-record;
            // failing here would report it once per host as a schema fault.
            if let Some(executed) = executed {
                expected_suite_totals[index] = match expected_suite_totals[index]
                    .unwrap_or(0usize)
                    .checked_add(executed)
                {
                    Some(total) => Some(total),
                    None => {
                        return Some("libtest suite expected executed count overflow".to_string())
                    }
                };
                if executed > 0 && outcome.required_tests.is_empty() {
                    return Some(format!(
                        "{host} executing libtest suite {} requires an exact named sentinel",
                        suite.target.descriptor()
                    ));
                }
            }
        }
    }
    if suite_packages != expected_packages {
        return Some(format!(
            "libtest suites cover packages {suite_packages:?}; expected {expected_packages:?}"
        ));
    }
    let mut has_applicable_host = false;
    for ((host, total), applicable_suites) in [
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
    ]
    .into_iter()
    .zip(expected_suite_totals)
    .zip(applicable_suite_counts)
    {
        if applicable_suites == 0 {
            continue;
        }
        if applicable_suites != target.required_suites.len() {
            return Some(format!(
                "libtest target mixes applicable and not-applicable suites on {host}"
            ));
        }
        has_applicable_host = true;
        if total == Some(0) {
            return Some(format!(
                "executing libtest-target count must be positive on {host}"
            ));
        }
    }
    if !has_applicable_host {
        return Some("libtest target must apply to at least one modeled desktop host".to_string());
    }
    let cargo_target = target.cargo_target();
    let target_error = match cargo_target {
        CargoTestTarget::Default => {
            exact_multi_suite_selection_error(cargo_args, &target.required_suites)
        }
        CargoTestTarget::Lib => {
            (!cargo_args.contains(&"--lib")).then(|| "libtest target requires --lib".to_string())
        }
        CargoTestTarget::Bin(name) => (!has_option_value(cargo_args, "--bin", name))
            .then(|| format!("libtest target requires --bin {name}")),
        CargoTestTarget::IntegrationTest(name) => (!has_option_value(cargo_args, "--test", name))
            .then(|| format!("libtest target requires --test {name}")),
        CargoTestTarget::DocTests(name) => (!cargo_args.contains(&"--doc"))
            .then(|| format!("libtest target requires --doc for crate target {name}")),
    };
    if target_error.is_some() {
        return target_error;
    }
    if cargo_target != CargoTestTarget::Default {
        if let Some(error) = exact_single_target_selection_error(cargo_args, cargo_target) {
            return Some(error);
        }
        let suite = &target.required_suites[0];
        if target.required_suites.len() != 1
            || suite.package != target.packages[0]
            || suite.target != cargo_target
        {
            return Some(
                "single-target libtest evidence must derive from exactly one matching suite"
                    .to_string(),
            );
        }
    }
    let expected_skips = target
        .required_suites
        .iter()
        .flat_map(|suite| suite.expectations.values())
        .flat_map(|(_, outcome)| outcome.into_iter())
        .flat_map(|outcome| outcome.expected_skipped.iter().copied())
        .collect::<BTreeSet<_>>();
    if !expected_skips.is_empty() && !target.selection.exact {
        return Some("libtest skip ledgers require exact matching with `--exact`".to_string());
    }
    if target.selection.exact {
        match target.selection.filter {
            Some(filter) => {
                for index in 0..3 {
                    let host = target.required_suites[0].expectations.values()[index].0;
                    let outcomes = target
                        .required_suites
                        .iter()
                        .filter_map(|suite| suite.expectations.values()[index].1)
                        .collect::<Vec<_>>();
                    if !outcomes.is_empty()
                        && !outcomes
                            .iter()
                            .any(|outcome| outcome.required_tests.contains(&filter))
                    {
                        return Some(format!(
                            "exact libtest filter `{filter}` must be a required discovered test on {host}"
                        ));
                    }
                }
            }
            None if expected_skips.is_empty() => {
                return Some(
                    "exact libtest execution requires a policy filter or skip ledger".to_string(),
                );
            }
            _ => {}
        }
    }
    let observed = match command_selection(args) {
        Ok(observed) => observed,
        Err(error) => return Some(error),
    };
    if observed.filter != target.selection.filter
        || observed.exact != target.selection.exact
        || observed.ignored_only != target.selection.ignored_only
        || observed.include_ignored != target.selection.include_ignored
    {
        return Some(format!(
            "libtest command selection filter={:?}, exact={}, ignored-only={}, include-ignored={} does not exactly match policy {:?}",
            observed.filter,
            observed.exact,
            observed.ignored_only,
            observed.include_ignored,
            target.selection
        ));
    }
    if !expected_skips.is_empty()
        && (target.selection.filter.is_some() || target.selection.ignored_only)
    {
        return Some(
            "libtest skip ledgers require an unfiltered, non-ignored broad selection".to_string(),
        );
    }
    let observed_skips = observed.skips.iter().copied().collect::<BTreeSet<_>>();
    if observed_skips != expected_skips {
        return Some(format!(
            "libtest command skips {observed_skips:?} do not exactly match policy {expected_skips:?}"
        ));
    }
    None
}

pub(super) fn acceptance_artifact_configuration_error(
    program: &str,
    args: &[&str],
) -> Option<String> {
    const COMMAND: [&str; 5] = ["test", "-p", "acacia-acceptance", "--test", "acceptance"];
    if program != "cargo" {
        return Some(
            "acceptance-artifact evidence requires the canonical Cargo acceptance runner"
                .to_owned(),
        );
    }
    (args != COMMAND.as_slice()).then(|| {
        format!(
            "acceptance-artifact evidence requires exact command `cargo {}`; found `cargo {}`",
            COMMAND.join(" "),
            args.join(" ")
        )
    })
}

fn duplicate_name<'a>(names: &'a [&str]) -> Option<&'a str> {
    let mut unique = BTreeSet::new();
    names
        .iter()
        .copied()
        .find(|name| name.is_empty() || !unique.insert(*name))
}

fn suite_name_ledger_error(
    suite: &LibtestSuite,
    host: &str,
    outcome: &LibtestOutcome,
) -> Option<String> {
    for (label, names) in [
        ("required", outcome.required_tests.as_slice()),
        ("expected ignored", outcome.expected_ignored.as_slice()),
        ("expected skipped", outcome.expected_skipped.as_slice()),
    ] {
        if let Some(duplicate) = duplicate_name(names) {
            return Some(format!(
                "{host} libtest suite {} has an empty or duplicated {label} test `{duplicate}`",
                suite.target.descriptor()
            ));
        }
    }
    for required in &outcome.required_tests {
        if outcome.expected_ignored.contains(required)
            || outcome.expected_skipped.contains(required)
        {
            return Some(format!(
                "{host} libtest suite {} cannot require non-executing test `{required}`",
                suite.target.descriptor()
            ));
        }
    }
    for ignored in &outcome.expected_ignored {
        if outcome.expected_skipped.contains(ignored) {
            return Some(format!(
                "{host} libtest suite {} cannot both ignore and skip `{ignored}`",
                suite.target.descriptor()
            ));
        }
    }
    None
}
