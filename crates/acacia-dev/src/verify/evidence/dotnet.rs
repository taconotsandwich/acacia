use std::collections::{BTreeMap, BTreeSet};

use super::inventory::{dotnet_passed_digest, valid_sha256, PassedInventoryReview};
use super::{captured_output, DotnetTestTarget, EvidenceArtifact};

mod configuration;
mod trx;

use self::configuration::dotnet_argument_contract_error;
use self::trx::TrxObservation;

pub(super) fn dotnet_test_configuration_error(
    program: &str,
    args: &[&str],
    target: &DotnetTestTarget,
) -> Option<String> {
    if program != "dotnet" || args.first().copied() != Some("test") {
        return Some("dotnet-test-target evidence requires a dotnet test command".to_string());
    }
    let expected_args = target.command.args();
    if args != expected_args {
        return Some(format!(
            "dotnet-test-target command arguments {args:?}; expected exactly {expected_args:?}"
        ));
    }
    if !valid_project_path(target.command.project) {
        return Some(
            "dotnet-test-target project must be a normalized relative in-tree .csproj path"
                .to_string(),
        );
    }
    if args.get(1).copied() != Some(target.command.project) {
        return Some(format!(
            "dotnet-test-target project `{}` does not match the dotnet command",
            target.command.project
        ));
    }
    if let Some(error) = dotnet_argument_contract_error(
        args,
        target.command.filter,
        target.command.artifacts_path,
        &target.command.properties,
        target.command.trx.results_directory,
    ) {
        return Some(error);
    }
    if !valid_trx_artifact(&target.command.trx) {
        return Some(
            "dotnet-test-target TRX artifact must be a normalized step-unique results directory ending in `/results.trx`"
                .to_string(),
        );
    }
    if args
        .iter()
        .any(|arg| *arg == "--no-build" || arg.starts_with("--no-build="))
    {
        return Some(
            "dotnet-test-target evidence cannot execute a stale build with --no-build".to_string(),
        );
    }
    let filters = option_values(args, &["--filter"]);
    let filter_arguments = args
        .iter()
        .filter(|arg| **arg == "--filter" || arg.starts_with("--filter="))
        .count();
    let expected_filters = target.command.filter.into_iter().collect::<Vec<_>>();
    if filter_arguments != expected_filters.len() || filters != expected_filters {
        return Some(format!(
            "dotnet-test-target command filters {filters:?}; expected exactly {expected_filters:?}"
        ));
    }
    let loggers = option_values(args, &["--logger", "-l"]);
    let logger_arguments = args
        .iter()
        .filter(|arg| {
            matches!(**arg, "--logger" | "-l")
                || arg.starts_with("--logger=")
                || arg.starts_with("-l=")
        })
        .count();
    if logger_arguments != 2
        || loggers
            != [
                "console;verbosity=detailed",
                target.command.trx.logger_argument,
            ]
    {
        return Some(
            "dotnet-test-target evidence requires exactly one detailed console logger and one bound TRX logger"
                .to_string(),
        );
    }
    if target.expected_executed == 0 {
        return Some("dotnet-test-target expected executed count must be positive".to_string());
    }
    if target.required_tests.is_empty() {
        return Some("dotnet-test-target requires at least one named test identity".to_string());
    }
    let mut names = BTreeSet::new();
    let mut required_cases = 0usize;
    for test in &target.required_tests {
        if !valid_method_identity(test.name) {
            return Some(
                "dotnet-test-target identities require a dotted base method name without whitespace or parameters"
                    .to_string(),
            );
        }
        if !names.insert(test.name) {
            return Some(format!(
                "dotnet-test-target duplicated required identity `{}`",
                test.name
            ));
        }
        let expected_displays = test.expected_displays();
        if expected_displays.is_empty() {
            return Some(format!(
                "dotnet-test-target identity `{}` has no exact case displays",
                test.name
            ));
        }
        let mut displays = BTreeSet::new();
        for display in expected_displays {
            if !displays.insert(display) {
                return Some(format!(
                    "dotnet-test-target identity `{}` duplicates exact case display `{display}`",
                    test.name
                ));
            }
            if !display_belongs_to_method(display, test.name) {
                return Some(format!(
                    "dotnet-test-target exact case display `{display}` does not belong to `{}`",
                    test.name
                ));
            }
        }
        required_cases = match required_cases.checked_add(test.expected_cases()) {
            Some(total) => total,
            None => {
                return Some("dotnet-test-target required case count overflowed usize".to_string())
            }
        };
    }
    if let Some(filter) = target.command.filter {
        if let Some(unselected) = target
            .required_tests
            .iter()
            .find(|test| !dotnet_filter_selects(filter, test.name))
        {
            return Some(format!(
                "dotnet-test-target filter `{filter}` cannot select required identity `{}`",
                unselected.name
            ));
        }
    }
    if required_cases > target.expected_executed {
        return Some(format!(
            "dotnet-test-target requires {required_cases} named cases but expects only {} executed tests",
            target.expected_executed
        ));
    }
    match target.passed_inventory_digest {
        None if required_cases != target.expected_executed => {
            return Some(format!(
                "dotnet-test-target requires a passed-inventory SHA-256 because {required_cases} named cases do not exhaust {} executed tests",
                target.expected_executed
            ))
        }
        Some(digest) if !valid_sha256(digest) => {
            return Some(format!(
                "dotnet-test-target has invalid passed-inventory SHA-256 `{digest}`"
            ))
        }
        _ => {}
    }
    None
}

fn valid_trx_artifact(trx: &super::DotnetTrxArtifact) -> bool {
    trx.logger_argument == "trx;LogFileName=results.trx"
        && trx
            .results_directory
            .starts_with("target/acacia-dev/dotnet-test-results/")
        && normalized_relative_path(trx.results_directory)
        && trx
            .path
            .strip_prefix(trx.results_directory)
            .is_some_and(|suffix| suffix == "/results.trx")
        && normalized_relative_path(trx.path)
}

fn dotnet_filter_selects(filter: &str, identity: &str) -> bool {
    const BROWSER_FILTER: &str = "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_";
    match filter {
        BROWSER_FILTER => {
            identity.contains("ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated")
                || identity.contains("Browser_")
        }
        _ => false,
    }
}

fn option_values<'a>(args: &'a [&str], options: &[&str]) -> Vec<&'a str> {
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
            }
        }
    }
    values
}

fn valid_method_identity(identity: &str) -> bool {
    !identity.is_empty()
        && identity.contains('.')
        && !identity.contains('(')
        && !identity.chars().any(char::is_whitespace)
}

fn display_belongs_to_method(display: &str, identity: &str) -> bool {
    display == identity
        || display
            .strip_prefix(identity)
            .is_some_and(|suffix| suffix.starts_with('(') && suffix.ends_with(')'))
}

fn valid_project_path(project: &str) -> bool {
    !project.is_empty()
        && project.ends_with(".csproj")
        && !project.starts_with(['-', '@', '/'])
        && !project.contains(['\\', ':'])
        && project
            .split('/')
            .all(|component| !matches!(component, "" | "." | ".."))
}

fn normalized_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with(['-', '@', '/'])
        && !path.contains(['\\', ':'])
        && path
            .split('/')
            .all(|component| !matches!(component, "" | "." | ".."))
}

pub(super) fn qualify_dotnet_test(
    target: &DotnetTestTarget,
    stdout: Option<&str>,
    stderr: Option<&str>,
    evidence_artifacts: &[EvidenceArtifact<'_>],
) -> Result<String, String> {
    captured_output(stdout, stderr)?;
    let observation = observe_dotnet(target, evidence_artifacts)?;
    if observation.passed.len() != target.expected_executed {
        return Err(format!(
            "dotnet TRX recorded {} passed results; expected exactly {}",
            observation.passed.len(),
            target.expected_executed
        ));
    }
    let mut passed_cases = BTreeMap::<&str, Vec<&str>>::new();
    for (identity, display) in &observation.passed {
        passed_cases
            .entry(identity.as_str())
            .or_default()
            .push(display.as_str());
    }

    for required in &target.required_tests {
        let mut observed = passed_cases.get(required.name).cloned().unwrap_or_default();
        observed.sort();
        let mut expected = required.expected_displays();
        expected.sort();
        if observed != expected {
            return Err(format!(
                "required dotnet test `{}` passed exact displays {observed:?}; expected {expected:?}",
                required.name
            ));
        }
    }
    let required_cases = target
        .required_tests
        .iter()
        .map(|test| test.expected_cases())
        .sum::<usize>();
    if required_cases == target.expected_executed {
        let mut expected = target
            .required_tests
            .iter()
            .flat_map(|test| {
                test.expected_displays()
                    .into_iter()
                    .map(|display| (test.name, display))
            })
            .collect::<Vec<_>>();
        expected.sort();
        let mut observed = observation
            .passed
            .iter()
            .map(|(identity, display)| (identity.as_str(), display.as_str()))
            .collect::<Vec<_>>();
        observed.sort();
        if observed != expected {
            return Err(format!(
                "dotnet TRX passed inventory {observed:?}; expected exactly {expected:?}"
            ));
        }
    }
    let actual_digest = dotnet_passed_digest(&observation.passed);
    match target.passed_inventory_digest {
        Some(expected_digest) if expected_digest == super::PENDING_PASSED_INVENTORY_DIGEST => {
            return Err(format!(
                "dotnet test still has a pending passed-inventory SHA-256; actual `{actual_digest}`"
            ))
        }
        Some(expected_digest) if actual_digest != expected_digest => {
            return Err(format!(
                "dotnet TRX passed-inventory SHA-256 was `{actual_digest}`; expected `{expected_digest}`"
            ))
        }
        None if required_cases != target.expected_executed => {
            return Err(format!(
                "dotnet test omitted the required passed-inventory SHA-256; actual `{actual_digest}`"
            ))
        }
        _ => {}
    }

    Ok(format!(
        "qualified exactly {} passed dotnet tests including {} required identit{}",
        observation.passed.len(),
        target.required_tests.len(),
        if target.required_tests.len() == 1 {
            "y"
        } else {
            "ies"
        }
    ))
}

pub(super) fn review_dotnet_test(
    target: &DotnetTestTarget,
    evidence_artifacts: &[EvidenceArtifact<'_>],
) -> Result<PassedInventoryReview, String> {
    let observation = observe_dotnet(target, evidence_artifacts)?;
    Ok(PassedInventoryReview::dotnet(observation.passed))
}

fn observe_dotnet(
    target: &DotnetTestTarget,
    evidence_artifacts: &[EvidenceArtifact<'_>],
) -> Result<TrxObservation, String> {
    let [artifact] = evidence_artifacts else {
        return Err(format!(
            "dotnet test requires exactly one TRX evidence artifact `{}`; found {}",
            target.command.trx.path,
            evidence_artifacts.len()
        ));
    };
    if artifact.path != target.command.trx.path {
        return Err(format!(
            "dotnet TRX evidence path `{}` does not match `{}`",
            artifact.path, target.command.trx.path
        ));
    }
    TrxObservation::parse(artifact.bytes)
}

#[cfg(test)]
mod tests;
