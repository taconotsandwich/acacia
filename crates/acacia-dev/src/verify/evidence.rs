use std::path::Path;

use serde_json::{json, Value};

mod acceptance;
mod acceptance_catalog;
mod configuration;
mod dotnet;
mod dotnet_contract;
mod error;
mod inventory;
mod libtest;
mod libtest_contract;

use self::acceptance::qualify_acceptance_artifact;
use self::acceptance_catalog::qualify_acceptance_catalog;
#[cfg(test)]
pub(crate) use self::configuration::cargo_command;
pub(crate) use self::configuration::is_test_command;
pub(crate) use self::configuration::no_op_mode_error;
use self::configuration::{
    acceptance_artifact_configuration_error, acceptance_catalog_configuration_error,
    artifact_inspection_configuration_error, is_compile_only_command, libtest_configuration_error,
    maintenance_command_error,
};
pub(crate) use self::configuration::{
    cargo_command_selection, command_selection, custom_harness_command_selection, enabled_features,
    target_selected_by, validate_cargo_test_catalog, CargoInventory, CargoSelectionCommand,
    CargoTargetSelector, CommandSelection, InventoryKind, InventoryPackage, InventoryTarget,
};
use self::dotnet::{dotnet_test_configuration_error, qualify_dotnet_test, review_dotnet_test};
pub(crate) use self::dotnet_contract::{
    DotnetTestCommand, DotnetTestIdentity, DotnetTestTarget, DotnetTrxArtifact,
};
pub(crate) use self::error::EvidenceError;
#[cfg(test)]
pub(crate) use self::inventory::libtest_passed_digest;
pub(crate) use self::inventory::parse_libtest_review;
use self::inventory::PassedInventoryReview;
use self::libtest::{qualify_libtest, review_libtest};
pub(crate) use self::libtest_contract::{
    current_host_triple, CargoTestTarget, HostExpectations, LibtestOutcome, LibtestSelection,
    LibtestSuite, LibtestTarget, ModeledHostScope,
};
use super::capability::RequiredCapabilityKind;

pub(crate) const PENDING_PASSED_INVENTORY_DIGEST: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct StepId(&'static str);

impl StepId {
    pub(crate) const fn new(value: &'static str) -> Self {
        Self(value)
    }

    pub(crate) const fn as_str(self) -> &'static str {
        self.0
    }

    pub(crate) fn is_valid(self) -> bool {
        valid_step_id(self.0)
    }
}

/// The same rule as `StepId::is_valid`, for text read at runtime that has no
/// static lifetime to become a `StepId` with.
pub(crate) fn valid_step_id(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
        })
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
}

pub(crate) struct EvidenceArtifact<'a> {
    pub(crate) path: &'static str,
    pub(crate) bytes: &'a [u8],
}

#[derive(Clone, Copy)]
pub(crate) struct CompletedProcessEvidence<'a> {
    pub(crate) step_id: StepId,
    pub(crate) repository_root: &'a Path,
    pub(crate) process_success: bool,
    pub(crate) stdout: Option<&'a str>,
    pub(crate) stderr: Option<&'a str>,
    pub(crate) artifacts: &'a [EvidenceArtifact<'a>],
    pub(crate) produced_artifacts: usize,
    pub(crate) required_artifacts: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AcceptanceArtifact {
    pub(crate) path: &'static str,
    pub(crate) partition: AcceptancePartition,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AcceptanceCatalog {
    pub(crate) paths: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum AcceptancePartition {
    Headless,
    Editor,
    Gpu,
    Managed,
    Network,
    AndroidArm64,
    WebWasm32,
    Windows,
    Ios,
    Android,
}

impl AcceptancePartition {
    pub(crate) const ALL: [Self; 10] = [
        Self::Headless,
        Self::Editor,
        Self::Gpu,
        Self::Managed,
        Self::Network,
        Self::AndroidArm64,
        Self::WebWasm32,
        Self::Windows,
        Self::Ios,
        Self::Android,
    ];

    pub(crate) const fn selector(self) -> &'static str {
        match self {
            Self::Headless => "automated/headless",
            Self::Editor => "automated/editor",
            Self::Gpu => "automated/gpu",
            Self::Managed => "automated/managed",
            Self::Network => "automated/network",
            Self::AndroidArm64 => "automated/platform/android-arm64",
            Self::WebWasm32 => "automated/platform/web-wasm32",
            Self::Windows => "automated/platform/windows",
            Self::Ios => "automated/platform/ios",
            Self::Android => "automated/platform/android",
        }
    }

    pub(crate) const fn environment(self) -> &'static str {
        match self {
            Self::Headless => "headless",
            Self::Editor => "editor",
            Self::Gpu => "gpu",
            Self::Managed => "managed",
            Self::Network => "network",
            Self::AndroidArm64 | Self::WebWasm32 | Self::Windows | Self::Ios | Self::Android => {
                "platform"
            }
        }
    }

    pub(crate) const fn platform_target(self) -> Option<&'static str> {
        match self {
            Self::Headless | Self::Editor | Self::Gpu | Self::Managed | Self::Network => None,
            Self::AndroidArm64 => Some("android-arm64"),
            Self::WebWasm32 => Some("web-wasm32"),
            Self::Windows => Some("windows"),
            Self::Ios => Some("ios"),
            Self::Android => Some("android"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ArtifactInspectionCommand {
    program: &'static str,
    args: Vec<&'static str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RequiredCapability {
    pub(crate) capability: RequiredCapabilityKind,
    pub(crate) oracle: Box<EvidencePolicy>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum EvidencePolicy {
    MaintenanceCommand,
    CompileOnly,
    LibtestTarget(LibtestTarget),
    DotnetTestTarget(DotnetTestTarget),
    AcceptanceArtifact(AcceptanceArtifact),
    AcceptanceCatalog(AcceptanceCatalog),
    ArtifactInspection(ArtifactInspectionCommand),
    RequiredCapability(RequiredCapability),
}

impl EvidencePolicy {
    pub(crate) fn libtest(selection: LibtestSelection, required_suites: Vec<LibtestSuite>) -> Self {
        let mut packages = Vec::new();
        for suite in &required_suites {
            if !packages.contains(&suite.package) {
                packages.push(suite.package);
            }
        }
        Self::LibtestTarget(LibtestTarget {
            packages,
            selection,
            required_suites,
        })
    }

    pub(crate) fn dotnet_test(
        command: DotnetTestCommand,
        required_tests: Vec<DotnetTestIdentity>,
        expected_executed: usize,
        passed_inventory_digest: Option<&'static str>,
    ) -> Self {
        Self::DotnetTestTarget(DotnetTestTarget {
            command,
            required_tests,
            expected_executed,
            passed_inventory_digest,
        })
    }

    pub(crate) const fn acceptance_artifact(
        path: &'static str,
        partition: AcceptancePartition,
    ) -> Self {
        Self::AcceptanceArtifact(AcceptanceArtifact { path, partition })
    }

    pub(crate) fn acceptance_catalog(paths: Vec<&'static str>) -> Self {
        Self::AcceptanceCatalog(AcceptanceCatalog { paths })
    }

    pub(crate) fn artifact_inspection(program: &'static str, args: Vec<&'static str>) -> Self {
        Self::ArtifactInspection(ArtifactInspectionCommand { program, args })
    }

    pub(crate) fn required_libtest(
        capability: RequiredCapabilityKind,
        selection: LibtestSelection,
        required_suites: Vec<LibtestSuite>,
    ) -> Self {
        Self::RequiredCapability(RequiredCapability {
            capability,
            oracle: Box::new(Self::libtest(selection, required_suites)),
        })
    }

    pub(crate) fn retain_libtest_hosts(&mut self, scope: ModeledHostScope) {
        match self {
            Self::LibtestTarget(target) => {
                for suite in &mut target.required_suites {
                    suite.retain_scope(scope);
                }
            }
            Self::RequiredCapability(required) => {
                required.oracle.retain_libtest_hosts(scope);
            }
            Self::MaintenanceCommand
            | Self::CompileOnly
            | Self::DotnetTestTarget(_)
            | Self::AcceptanceArtifact(_)
            | Self::AcceptanceCatalog(_)
            | Self::ArtifactInspection(_) => {}
        }
    }

    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::MaintenanceCommand => "maintenance-command",
            Self::CompileOnly => "compile-only",
            Self::LibtestTarget(_) => "libtest-target",
            Self::DotnetTestTarget(_) => "dotnet-test-target",
            Self::AcceptanceArtifact(_) => "acceptance-artifact",
            Self::AcceptanceCatalog(_) => "acceptance-catalog",
            Self::ArtifactInspection(_) => "artifact-inspection",
            Self::RequiredCapability(_) => "required-capability",
        }
    }

    pub(crate) fn required_capability(&self) -> Option<RequiredCapabilityKind> {
        match self {
            Self::RequiredCapability(required) => Some(required.capability),
            _ => None,
        }
    }

    pub(crate) fn is_libtest(&self) -> bool {
        self.libtest_target().is_some()
    }

    pub(crate) fn libtest_target(&self) -> Option<&LibtestTarget> {
        match self {
            Self::LibtestTarget(target) => Some(target),
            Self::RequiredCapability(required) => required.oracle.libtest_target(),
            _ => None,
        }
    }

    pub(crate) fn is_dotnet_test(&self) -> bool {
        match self {
            Self::DotnetTestTarget(_) => true,
            Self::RequiredCapability(required) => required.oracle.is_dotnet_test(),
            _ => false,
        }
    }

    pub(crate) fn is_acceptance_artifact(&self) -> bool {
        matches!(self, Self::AcceptanceArtifact(_))
    }

    pub(crate) fn artifact_required_path_error(
        &self,
        required_artifacts: &[&str],
    ) -> Option<String> {
        match self {
            Self::ArtifactInspection(command) => {
                for (index, path) in required_artifacts.iter().copied().enumerate() {
                    if required_artifacts[..index].contains(&path) {
                        return Some(format!(
                            "artifact inspection duplicates required artifact `{path}`"
                        ));
                    }
                    let occurrences = command
                        .args
                        .iter()
                        .filter(|argument| **argument == path)
                        .count();
                    let inspection_occurrences =
                        match (command.program, command.args.first().copied()) {
                            ("grep", _) => usize::from(
                                command
                                    .args
                                    .last()
                                    .is_some_and(|argument| *argument == path),
                            ),
                            ("cargo" | "dotnet", Some("run")) => command
                                .args
                                .iter()
                                .position(|argument| *argument == "--")
                                .map_or(&[][..], |separator| &command.args[separator + 1..])
                                .iter()
                                .filter(|argument| **argument == path)
                                .count(),
                            _ => occurrences,
                        };
                    if occurrences != 1 || inspection_occurrences != 1 {
                        return Some(format!(
                            "artifact inspection command must consume required artifact `{path}` exactly once; found {occurrences} total and {inspection_occurrences} inspection operands"
                        ));
                    }
                }
                None
            }
            Self::AcceptanceCatalog(catalog) => {
                (required_artifacts != catalog.paths).then(|| {
                    format!(
                        "complete acceptance catalog requires exact artifacts {:?}; found {required_artifacts:?}",
                        catalog.paths
                    )
                })
            }
            Self::RequiredCapability(required) => required
                .oracle
                .artifact_required_path_error(required_artifacts),
            _ => None,
        }
    }

    pub(crate) fn evidence_artifact_path_error(&self, paths: &[&str]) -> Option<String> {
        match self {
            Self::DotnetTestTarget(target) => (paths != [target.command.trx.path]).then(|| {
                format!(
                    "dotnet test evidence requires exactly TRX artifact `{}`; found {paths:?}",
                    target.command.trx.path
                )
            }),
            Self::AcceptanceArtifact(artifact) => (paths != [artifact.path]).then(|| {
                format!(
                    "acceptance evidence requires exactly canonical artifact `{}`; found {paths:?}",
                    artifact.path
                )
            }),
            Self::RequiredCapability(required) => {
                required.oracle.evidence_artifact_path_error(paths)
            }
            _ if paths.is_empty() => None,
            _ => Some(format!(
                "{} evidence does not accept produced evidence artifacts {paths:?}",
                self.kind()
            )),
        }
    }

    pub(crate) fn requires_fresh_execution(&self) -> bool {
        match self {
            Self::LibtestTarget(_)
            | Self::DotnetTestTarget(_)
            | Self::AcceptanceArtifact(_)
            | Self::AcceptanceCatalog(_) => true,
            Self::RequiredCapability(required) => required.oracle.requires_fresh_execution(),
            Self::MaintenanceCommand | Self::CompileOnly | Self::ArtifactInspection(_) => false,
        }
    }

    pub(crate) fn inspects_failed_process(&self) -> bool {
        match self {
            Self::RequiredCapability(required) => required.oracle.inspects_failed_process(),
            _ => matches!(self, Self::LibtestTarget(_) | Self::AcceptanceArtifact(_)),
        }
    }

    pub(crate) fn descriptor(&self) -> String {
        match self {
            Self::MaintenanceCommand | Self::CompileOnly => self.kind().to_string(),
            Self::ArtifactInspection(command) => format!(
                "artifact-inspection:program={:?}:args={:?}",
                command.program, command.args
            ),
            Self::LibtestTarget(target) => {
                format!("libtest-target:{}", target.descriptor())
            }
            Self::DotnetTestTarget(target) => {
                format!("dotnet-test-target:{}", target.descriptor())
            }
            Self::AcceptanceArtifact(artifact) => format!(
                "acceptance-artifact:path={:?}:target={}",
                artifact.path,
                artifact.partition.selector()
            ),
            Self::AcceptanceCatalog(catalog) => {
                format!("acceptance-catalog:paths={:?}", catalog.paths)
            }
            Self::RequiredCapability(required) => format!(
                "required-capability:{}:{}",
                required.capability.as_str(),
                required.oracle.descriptor()
            ),
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        match self {
            Self::MaintenanceCommand | Self::CompileOnly => {
                json!({ "kind": self.kind() })
            }
            Self::ArtifactInspection(command) => json!({
                "kind": self.kind(),
                "program": command.program,
                "args": &command.args,
            }),
            Self::LibtestTarget(target) => target.to_json(),
            Self::DotnetTestTarget(target) => target.to_json(),
            Self::AcceptanceArtifact(artifact) => json!({
                "kind": self.kind(),
                "path": artifact.path,
                "target": artifact.partition.selector(),
                "mediaType": "application/vnd.acacia.acceptance.automated-evidence+ndjson",
            }),
            Self::AcceptanceCatalog(catalog) => json!({
                "kind": self.kind(),
                "paths": &catalog.paths,
                "mediaType": "application/vnd.acacia.acceptance.automated-evidence+ndjson",
            }),
            Self::RequiredCapability(required) => json!({
                "kind": self.kind(),
                "capability": required.capability.as_str(),
                "oracle": required.oracle.to_json(),
            }),
        }
    }

    pub(crate) fn configuration_error(
        &self,
        program: &str,
        args: &[&str],
        produced_artifacts: usize,
        required_artifacts: usize,
    ) -> Option<String> {
        if let Some(error) = no_op_mode_error(program, args) {
            return Some(error);
        }
        match self {
            Self::MaintenanceCommand => maintenance_command_error(program, args),
            Self::CompileOnly => (!is_compile_only_command(program, args)).then(|| {
                "compile-only evidence requires cargo build/check or cargo test --no-run"
                    .to_string()
            }),
            Self::LibtestTarget(target) => libtest_configuration_error(program, args, target),
            Self::DotnetTestTarget(target) => {
                dotnet_test_configuration_error(program, args, target)
            }
            Self::AcceptanceArtifact(_) => acceptance_artifact_configuration_error(program, args),
            Self::AcceptanceCatalog(catalog) => acceptance_catalog_configuration_error(
                program,
                args,
                catalog,
                produced_artifacts,
                required_artifacts,
            ),
            Self::ArtifactInspection(command) => artifact_inspection_configuration_error(
                program,
                args,
                command,
                produced_artifacts,
                required_artifacts,
            ),
            Self::RequiredCapability(required) => required.oracle.configuration_error(
                program,
                args,
                produced_artifacts,
                required_artifacts,
            ),
        }
    }

    #[cfg(test)]
    pub(crate) fn qualify(
        &self,
        stdout: Option<&str>,
        stderr: Option<&str>,
        produced_artifacts: usize,
        required_artifacts: usize,
    ) -> Result<String, String> {
        self.qualify_completed_process(CompletedProcessEvidence {
            step_id: StepId::new("test.fixture"),
            repository_root: Path::new("."),
            process_success: true,
            stdout,
            stderr,
            artifacts: &[],
            produced_artifacts,
            required_artifacts,
        })
        .map_err(|error| error.to_string())
    }

    pub(crate) fn qualify_completed_process(
        &self,
        input: CompletedProcessEvidence<'_>,
    ) -> Result<String, EvidenceError> {
        let CompletedProcessEvidence {
            step_id,
            repository_root,
            process_success,
            stdout,
            stderr,
            artifacts,
            produced_artifacts,
            required_artifacts,
        } = input;
        match self {
            Self::MaintenanceCommand => Ok("qualified by command exit contract".to_string()),
            Self::CompileOnly => Ok("qualified as compile-only; no tests claimed".to_string()),
            Self::LibtestTarget(target) => {
                qualify_libtest(step_id, target, process_success, stdout, stderr)
                    .map_err(Into::into)
            }
            Self::DotnetTestTarget(target) => {
                qualify_dotnet_test(target, stdout, stderr, artifacts).map_err(Into::into)
            }
            Self::AcceptanceArtifact(artifact) => qualify_acceptance_artifact(
                artifact,
                repository_root,
                process_success,
                stdout,
                stderr,
                artifacts,
            )
            .map_err(Into::into),
            Self::AcceptanceCatalog(catalog) => {
                qualify_acceptance_catalog(catalog, repository_root, stdout, stderr)
                    .map_err(Into::into)
            }
            Self::ArtifactInspection(_) => {
                qualify_artifacts(produced_artifacts, required_artifacts).map_err(Into::into)
            }
            Self::RequiredCapability(required) => required
                .oracle
                .qualify_completed_process(CompletedProcessEvidence {
                    step_id,
                    repository_root,
                    process_success,
                    stdout,
                    stderr,
                    artifacts,
                    produced_artifacts,
                    required_artifacts,
                })
                .map(|detail| format!("{} capability: {detail}", required.capability.as_str())),
        }
    }

    pub(crate) fn passed_inventory_review(
        &self,
        input: CompletedProcessEvidence<'_>,
    ) -> Result<Option<PassedInventoryReview>, EvidenceError> {
        match self {
            Self::LibtestTarget(target) => review_libtest(
                input.step_id,
                target,
                input.process_success,
                input.stdout,
                input.stderr,
            )
            .map(Some)
            .map_err(Into::into),
            Self::DotnetTestTarget(target) => review_dotnet_test(target, input.artifacts)
                .map(Some)
                .map_err(Into::into),
            Self::RequiredCapability(required) => required.oracle.passed_inventory_review(input),
            Self::MaintenanceCommand
            | Self::CompileOnly
            | Self::AcceptanceArtifact(_)
            | Self::AcceptanceCatalog(_)
            | Self::ArtifactInspection(_) => Ok(None),
        }
    }
}

fn qualify_artifacts(
    produced_artifacts: usize,
    required_artifacts: usize,
) -> Result<String, String> {
    let count = produced_artifacts + required_artifacts;
    if count == 0 {
        Err("artifact inspection declared no artifacts".to_string())
    } else {
        Ok(format!(
            "inspected {count} declared workspace artifact{}",
            if count == 1 { "" } else { "s" }
        ))
    }
}

pub(super) fn captured_output(
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let (Some(stdout), Some(stderr)) = (stdout, stderr) else {
        return Err("evidence policy requires captured stdout and stderr logs".to_string());
    };
    Ok(format!("{stdout}\n{stderr}"))
}
