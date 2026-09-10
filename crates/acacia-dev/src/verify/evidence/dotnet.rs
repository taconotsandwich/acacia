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
        target.command.project,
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
    Ok(format!(
        "qualified exactly {} passed dotnet tests",
        observation.passed.len()
    ))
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
#[path = "../../tests/verify/evidence/dotnet/mod.rs"]
mod tests;
