use serde_json::{json, Value};

mod configuration;
mod dotnet;
mod dotnet_contract;
mod inventory;
mod libtest;
mod libtest_contract;

#[cfg(test)]
pub(crate) use self::configuration::cargo_command;
pub(crate) use self::configuration::is_test_command;
pub(crate) use self::configuration::no_op_mode_error;
use self::configuration::{
    artifact_inspection_configuration_error, custom_harness_configuration_error,
    is_compile_only_command, libtest_configuration_error, maintenance_command_error,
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
use self::inventory::PassedInventoryReview;
use self::libtest::{qualify_libtest, review_libtest};
pub(crate) use self::libtest_contract::{
    current_host_triple, CargoTestTarget, HostExpectations, LibtestOutcome, LibtestSelection,
    LibtestSuite, LibtestTarget, ModeledHostScope,
};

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
        !self.0.is_empty()
            && self.0.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
            })
            && self
                .0
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_lowercase())
    }
}

pub(crate) struct EvidenceArtifact<'a> {
    pub(crate) path: &'static str,
    pub(crate) bytes: &'a [u8],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CustomHarness {
    pub(crate) success_marker: &'static str,
    pub(crate) count_prefix: &'static str,
    pub(crate) minimum_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ArtifactInspectionCommand {
    program: &'static str,
    args: Vec<&'static str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RequiredCapability {
    pub(crate) capability: &'static str,
    pub(crate) oracle: Box<EvidencePolicy>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum EvidencePolicy {
    MaintenanceCommand,
    CompileOnly,
    LibtestTarget(LibtestTarget),
    DotnetTestTarget(DotnetTestTarget),
    CustomHarness(CustomHarness),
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

    pub(crate) fn custom_harness(
        success_marker: &'static str,
        count_prefix: &'static str,
        minimum_count: usize,
    ) -> Self {
        Self::CustomHarness(CustomHarness {
            success_marker,
            count_prefix,
            minimum_count,
        })
    }

    pub(crate) fn artifact_inspection(program: &'static str, args: Vec<&'static str>) -> Self {
        Self::ArtifactInspection(ArtifactInspectionCommand { program, args })
    }

    pub(crate) fn required_libtest(
        capability: &'static str,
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
            | Self::CustomHarness(_)
            | Self::ArtifactInspection(_) => {}
        }
    }

    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::MaintenanceCommand => "maintenance-command",
            Self::CompileOnly => "compile-only",
            Self::LibtestTarget(_) => "libtest-target",
            Self::DotnetTestTarget(_) => "dotnet-test-target",
            Self::CustomHarness(_) => "custom-harness",
            Self::ArtifactInspection(_) => "artifact-inspection",
            Self::RequiredCapability(_) => "required-capability",
        }
    }

    pub(crate) fn required_capability(&self) -> Option<&'static str> {
        match self {
            Self::RequiredCapability(required) => Some(required.capability),
            _ => None,
        }
    }

    pub(crate) fn is_libtest(&self) -> bool {
        match self {
            Self::LibtestTarget(_) => true,
            Self::RequiredCapability(required) => required.oracle.is_libtest(),
            _ => false,
        }
    }

    pub(crate) fn is_dotnet_test(&self) -> bool {
        match self {
            Self::DotnetTestTarget(_) => true,
            Self::RequiredCapability(required) => required.oracle.is_dotnet_test(),
            _ => false,
        }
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
            Self::LibtestTarget(_) | Self::DotnetTestTarget(_) | Self::CustomHarness(_) => true,
            Self::RequiredCapability(required) => required.oracle.requires_fresh_execution(),
            Self::MaintenanceCommand | Self::CompileOnly | Self::ArtifactInspection(_) => false,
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
            Self::CustomHarness(harness) => format!(
                "custom-harness:success={:?}:count-prefix={:?}:minimum={}",
                harness.success_marker, harness.count_prefix, harness.minimum_count
            ),
            Self::RequiredCapability(required) => format!(
                "required-capability:{}:{}",
                required.capability,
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
            Self::CustomHarness(harness) => custom_harness_json(harness),
            Self::RequiredCapability(required) => json!({
                "kind": self.kind(),
                "capability": required.capability,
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
            Self::CustomHarness(harness) => {
                custom_harness_configuration_error(program, args, harness)
            }
            Self::ArtifactInspection(command) => artifact_inspection_configuration_error(
                program,
                args,
                command,
                produced_artifacts,
                required_artifacts,
            ),
            Self::RequiredCapability(required) => {
                if required.capability.is_empty() {
                    Some("required-capability evidence requires a capability name".to_string())
                } else {
                    required.oracle.configuration_error(
                        program,
                        args,
                        produced_artifacts,
                        required_artifacts,
                    )
                }
            }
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
        self.qualify_with_artifacts(stdout, stderr, &[], produced_artifacts, required_artifacts)
    }

    pub(crate) fn qualify_with_artifacts(
        &self,
        stdout: Option<&str>,
        stderr: Option<&str>,
        evidence_artifacts: &[EvidenceArtifact<'_>],
        produced_artifacts: usize,
        required_artifacts: usize,
    ) -> Result<String, String> {
        match self {
            Self::MaintenanceCommand => Ok("qualified by command exit contract".to_string()),
            Self::CompileOnly => Ok("qualified as compile-only; no tests claimed".to_string()),
            Self::LibtestTarget(target) => qualify_libtest(target, stdout, stderr),
            Self::DotnetTestTarget(target) => {
                qualify_dotnet_test(target, stdout, stderr, evidence_artifacts)
            }
            Self::CustomHarness(harness) => qualify_custom_harness(harness, stdout, stderr),
            Self::ArtifactInspection(_) => {
                qualify_artifacts(produced_artifacts, required_artifacts)
            }
            Self::RequiredCapability(required) => required
                .oracle
                .qualify_with_artifacts(
                    stdout,
                    stderr,
                    evidence_artifacts,
                    produced_artifacts,
                    required_artifacts,
                )
                .map(|detail| format!("{} capability: {detail}", required.capability)),
        }
    }

    pub(crate) fn passed_inventory_review(
        &self,
        stdout: Option<&str>,
        stderr: Option<&str>,
        evidence_artifacts: &[EvidenceArtifact<'_>],
    ) -> Result<Option<PassedInventoryReview>, String> {
        match self {
            Self::LibtestTarget(target) => review_libtest(target, stdout, stderr).map(Some),
            Self::DotnetTestTarget(target) => {
                review_dotnet_test(target, evidence_artifacts).map(Some)
            }
            Self::RequiredCapability(required) => {
                required
                    .oracle
                    .passed_inventory_review(stdout, stderr, evidence_artifacts)
            }
            Self::MaintenanceCommand
            | Self::CompileOnly
            | Self::CustomHarness(_)
            | Self::ArtifactInspection(_) => Ok(None),
        }
    }
}

fn custom_harness_json(harness: &CustomHarness) -> Value {
    json!({
        "kind": "custom-harness",
        "successMarker": harness.success_marker,
        "countPrefix": harness.count_prefix,
        "minimumCount": harness.minimum_count,
    })
}

fn qualify_custom_harness(
    harness: &CustomHarness,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let output = captured_output(stdout, stderr)?;
    match output.match_indices(harness.success_marker).count() {
        0 => {
            return Err(format!(
                "custom harness omitted success marker {:?}",
                harness.success_marker
            ))
        }
        1 => {}
        count => {
            return Err(format!(
                "custom harness emitted success marker {:?} {count} times; expected exactly once",
                harness.success_marker
            ))
        }
    }
    let count = unique_numeric_count_after(&output, harness.count_prefix)?;
    if count < harness.minimum_count {
        return Err(format!(
            "custom harness reported count {count}; required at least {}",
            harness.minimum_count
        ));
    }
    Ok(format!(
        "custom harness reported count {count} after {:?}",
        harness.count_prefix
    ))
}

fn unique_numeric_count_after(output: &str, prefix: &str) -> Result<usize, String> {
    let mut matches = output.match_indices(prefix);
    let Some((index, _)) = matches.next() else {
        return Err(format!(
            "custom harness omitted numeric count after {prefix:?}"
        ));
    };
    if matches.next().is_some() {
        return Err(format!(
            "custom harness emitted count prefix {prefix:?} more than once"
        ));
    }
    let value = output[index + prefix.len()..].trim_start();
    let digits = value
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>();
    if digits.is_empty() {
        return Err(format!(
            "custom harness emitted a non-numeric count after {prefix:?}"
        ));
    }
    digits
        .parse()
        .map_err(|error| format!("custom harness count `{digits}` is invalid: {error}"))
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
