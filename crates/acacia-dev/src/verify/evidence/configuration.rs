use std::collections::BTreeSet;

use super::{
    AcceptanceCatalog, ArtifactInspectionCommand, CargoTestTarget, LibtestRunner, LibtestTarget,
};

mod selection;

use self::selection::{
    args_before_harness, cargo_source_override_error, command_is_package_wide,
    exact_multi_suite_selection_error, exact_single_target_selection_error, has_option_value,
    option_values,
};

pub(crate) use self::selection::{
    breadth_packages, cargo_command_selection, command_selection, custom_harness_command_selection,
    enabled_features, target_selected_by, validate_cargo_test_catalog, CargoInventory,
    CargoSelectionCommand, CargoTargetSelector, CommandSelection, InventoryKind, InventoryPackage,
    InventoryTarget,
};

pub(crate) fn is_test_command(program: &str, args: &[&str]) -> bool {
    match program {
        "cargo" => {
            cargo_command(args).is_some_and(|(command, _)| command == "test")
                || args.starts_with(&["nextest", "run"])
        }
        "dotnet" => args.first().copied() == Some("test"),
        _ => false,
    }
}

pub(super) fn is_compile_only_command(program: &str, args: &[&str]) -> bool {
    match program {
        "cargo" => match cargo_command(args) {
            Some(("build" | "check", _)) => true,
            Some(("hack", ["check", ..])) => true,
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
            "-h" | "--help"
                | "-V"
                | "--version"
                | "--list"
                | "--unit-graph"
                | "--build-plan"
                | "--print-command-list"
                | "--remove-dev-deps"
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
            if matches!(args, ["-q", needle, path] | ["-q", "-a", needle, path]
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
            "grep artifact inspection requires `grep -q NEEDLE PATH` (with optional `-a`) and one required artifact"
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
    let prefix: &[&str] = match target.runner {
        LibtestRunner::Cargo => &["test"],
        LibtestRunner::Nextest => &["nextest", "run"],
    };
    if program != "cargo" || !args.starts_with(prefix) {
        return Some(format!(
            "libtest-target evidence requires cargo {}",
            prefix.join(" ")
        ));
    }
    if target.runner == LibtestRunner::Nextest {
        if target.selection.package_wide
            || target
                .required_suites
                .iter()
                .any(|suite| matches!(suite.target, CargoTestTarget::DocTests(_)))
        {
            return Some(
                "nextest evidence requires explicit binary targets; doctests use Cargo".into(),
            );
        }
        if args.iter().any(|arg| {
            [
                "--profile",
                "--jobs",
                "-j",
                "--test-threads",
                "--format",
                "--nocapture",
                "--shuffle",
                "--color",
                "--message-format",
            ]
            .iter()
            .any(|option| *arg == *option || arg.starts_with(&format!("{option}=")))
        }) {
            return Some(
                "nextest execution and output options are owned by the verifier profile".into(),
            );
        }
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
        for (index, applicable) in suite.expectations.values().into_iter().enumerate() {
            if applicable.1.is_some() {
                applicable_suite_counts[index] += 1;
            }
        }
    }
    if suite_packages != expected_packages {
        return Some(format!(
            "libtest suites cover packages {suite_packages:?}; expected {expected_packages:?}"
        ));
    }
    let mut has_applicable_host = false;
    for (host, applicable_suites) in [
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
    ]
    .into_iter()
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
    if target.selection.exact && target.selection.filter.is_none() {
        return Some("exact libtest execution requires a policy filter".to_string());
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
    // A step must not quietly drop tests from its own run, so a libtest command carries no
    // `--skip` at all; excluding a test is the test's own `#[ignore]` to declare, in its source.
    if !observed.skips.is_empty() {
        return Some(format!(
            "libtest command skips {:?}; a step may not exclude tests from its own run",
            observed.skips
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
