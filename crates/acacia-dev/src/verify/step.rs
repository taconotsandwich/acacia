use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::File,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use crate::{
    process_helpers::{exit_status_label, step_log_paths},
    ui_session::ui_session_unavailable,
};

use super::{
    artifact::{
        clear_produced_artifacts, required_artifacts_unchanged, resolve_workspace_path,
        snapshot_artifact_digests, validate_artifact_content, validate_artifact_declarations,
        validate_output_artifact, ArtifactKind, WorkspaceArtifact,
    },
    cache::file_digest,
    evidence::{
        current_host_triple, is_test_command, EvidenceArtifact, EvidencePolicy, ModeledHostScope,
        StepId,
    },
    process::spawn_isolated_process,
    report::{StepOutcome, StepReport},
    step_support::{host_unavailable, read_evidence_artifacts, read_log},
};

mod review;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StepKind {
    Command,
    HostRequired(HostPlatform),
    UiSessionRequired(UiPlatform),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HostPlatform {
    LinuxX86_64,
    MacOsAarch64,
    UnixDesktop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum UiPlatform {
    LinuxKde,
    MacOs,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Step {
    pub(crate) id: StepId,
    pub(crate) name: &'static str,
    pub(crate) program: &'static str,
    pub(crate) args: Vec<&'static str>,
    pub(crate) env: Vec<(&'static str, &'static str)>,
    pub(crate) workspace_env: Vec<(&'static str, &'static str)>,
    pub(crate) produced_artifacts: Vec<WorkspaceArtifact>,
    pub(crate) evidence_artifacts: Vec<WorkspaceArtifact>,
    pub(crate) required_artifacts: Vec<WorkspaceArtifact>,
    pub(crate) kind: StepKind,
    pub(crate) evidence_policy: EvidencePolicy,
    pub(crate) timeout: Duration,
    // GPU or live-window steps must re-run because same-tree caching would skip them.
    pub(crate) no_cache: bool,
}

impl Step {
    pub(crate) fn command(
        id: &'static str,
        name: &'static str,
        program: &'static str,
        args: Vec<&'static str>,
    ) -> Self {
        Self {
            id: StepId::new(id),
            name,
            program,
            args,
            env: Vec::new(),
            workspace_env: Vec::new(),
            produced_artifacts: Vec::new(),
            evidence_artifacts: Vec::new(),
            required_artifacts: Vec::new(),
            kind: StepKind::Command,
            evidence_policy: EvidencePolicy::MaintenanceCommand,
            timeout: Duration::from_secs(120),
            no_cache: false,
        }
    }

    pub(super) fn ui(
        id: &'static str,
        name: &'static str,
        platform: UiPlatform,
        program: &'static str,
        args: Vec<&'static str>,
    ) -> Self {
        Self {
            id: StepId::new(id),
            name,
            program,
            args,
            env: Vec::new(),
            workspace_env: Vec::new(),
            produced_artifacts: Vec::new(),
            evidence_artifacts: Vec::new(),
            required_artifacts: Vec::new(),
            kind: StepKind::UiSessionRequired(platform),
            evidence_policy: EvidencePolicy::MaintenanceCommand,
            timeout: Duration::from_secs(120),
            no_cache: true,
        }
    }

    pub(crate) fn requiring_host(mut self, platform: HostPlatform) -> Self {
        self.kind = StepKind::HostRequired(platform);
        self.retain_evidence_for_kind();
        self
    }

    pub(crate) fn no_cache(mut self) -> Self {
        self.no_cache = true;
        self
    }

    pub(crate) fn with_evidence(mut self, evidence_policy: EvidencePolicy) -> Self {
        if self.program == "cargo" && evidence_policy.is_libtest() {
            self.env.retain(|(key, _)| *key != "CARGO_BUILD_TARGET");
            if let Some(target) = current_host_triple() {
                self.env.push(("CARGO_BUILD_TARGET", target));
            }
        }
        self.evidence_policy = evidence_policy;
        self.retain_evidence_for_kind();
        self
    }

    pub(crate) fn with_artifact_evidence(self) -> Self {
        let evidence = EvidencePolicy::artifact_inspection(self.program, self.args.clone());
        self.with_evidence(evidence)
    }

    fn retain_evidence_for_kind(&mut self) {
        let scope = match self.kind {
            StepKind::Command => return,
            StepKind::HostRequired(HostPlatform::LinuxX86_64)
            | StepKind::UiSessionRequired(UiPlatform::LinuxKde) => ModeledHostScope::LinuxX86_64,
            StepKind::HostRequired(HostPlatform::MacOsAarch64)
            | StepKind::UiSessionRequired(UiPlatform::MacOs) => ModeledHostScope::MacosAarch64,
            StepKind::HostRequired(HostPlatform::UnixDesktop) => ModeledHostScope::UnixDesktop,
        };
        self.evidence_policy.retain_libtest_hosts(scope);
    }

    pub(crate) fn with_env(mut self, key: &'static str, value: &'static str) -> Self {
        self.env.push((key, value));
        self
    }

    pub(crate) fn with_workspace_env(
        mut self,
        key: &'static str,
        relative_path: &'static str,
    ) -> Self {
        self.workspace_env.push((key, relative_path));
        self
    }

    pub(crate) fn producing_workspace_artifact(mut self, relative_path: &'static str) -> Self {
        self.produced_artifacts.push(WorkspaceArtifact {
            path: relative_path,
            kind: ArtifactKind::File,
        });
        self
    }

    pub(crate) fn producing_workspace_executable(mut self, relative_path: &'static str) -> Self {
        self.produced_artifacts.push(WorkspaceArtifact {
            path: relative_path,
            kind: ArtifactKind::Executable,
        });
        self
    }

    pub(crate) fn producing_workspace_evidence(mut self, relative_path: &'static str) -> Self {
        self.evidence_artifacts.push(WorkspaceArtifact {
            path: relative_path,
            kind: ArtifactKind::File,
        });
        self
    }

    pub(crate) fn requiring_workspace_artifact(mut self, relative_path: &'static str) -> Self {
        self.required_artifacts.push(WorkspaceArtifact {
            path: relative_path,
            kind: ArtifactKind::File,
        });
        self
    }

    pub(crate) fn requiring_workspace_executable(mut self, relative_path: &'static str) -> Self {
        self.required_artifacts.push(WorkspaceArtifact {
            path: relative_path,
            kind: ArtifactKind::Executable,
        });
        self
    }

    pub(super) fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub(super) fn display_with_timeout(&self, timeout: Duration) -> String {
        let marker = match self.kind {
            StepKind::Command => "",
            StepKind::HostRequired(HostPlatform::LinuxX86_64) => "[requires-linux-x86_64] ",
            StepKind::HostRequired(HostPlatform::MacOsAarch64) => "[requires-macos-aarch64] ",
            StepKind::HostRequired(HostPlatform::UnixDesktop) => "[requires-unix-desktop] ",
            StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "[requires-linux-kde-gui] ",
            StepKind::UiSessionRequired(UiPlatform::MacOs) => "[requires-macos-gui] ",
        };
        format!("{marker}timeout={}s {}", timeout.as_secs(), self.name)
    }

    pub(super) fn command_words(&self) -> Vec<String> {
        let mut words = Vec::new();
        for (key, value) in &self.env {
            words.push(format!("{key}={value}"));
        }
        for (key, relative_path) in &self.workspace_env {
            words.push(format!("{key}=<workspace>/{relative_path}"));
        }
        words.push(self.program.to_string());
        words.extend(self.args.iter().map(|arg| (*arg).to_string()));
        words
    }

    pub(crate) fn fingerprint_salt(&self, effective_timeout: Duration) -> String {
        let mut fields = self.command_words();
        fields.push(format!("step_id={}", self.id.as_str()));
        fields.push(format!("evidence={}", self.evidence_policy.descriptor()));
        fields.push(format!(
            "effective_timeout_nanos={}",
            effective_timeout.as_nanos()
        ));
        fields.extend(
            self.produced_artifacts.iter().map(|artifact| {
                format!("produces:{:?}=<workspace>/{}", artifact.kind, artifact.path)
            }),
        );
        fields.extend(
            self.evidence_artifacts.iter().map(|artifact| {
                format!("evidence:{:?}=<workspace>/{}", artifact.kind, artifact.path)
            }),
        );
        fields.extend(
            self.required_artifacts.iter().map(|artifact| {
                format!("requires:{:?}=<workspace>/{}", artifact.kind, artifact.path)
            }),
        );
        fields.push(format!("environment={}", self.required_environment()));
        fields.push(format!("no_cache={}", self.no_cache));
        fields.join("\n")
    }

    pub(super) fn cache_artifact_digests(&self, root: &Path) -> Option<BTreeMap<String, String>> {
        let mut digests = BTreeMap::new();
        for (role, artifacts) in [
            ("produced", self.produced_artifacts.as_slice()),
            ("evidence", self.evidence_artifacts.as_slice()),
            ("required", self.required_artifacts.as_slice()),
        ] {
            for artifact in artifacts {
                let path = validate_artifact_content(root, artifact, role != "required").ok()?;
                let digest = file_digest(root, &path)?;
                digests.insert(
                    format!("{role}:{:?}:{}", artifact.kind, artifact.path),
                    digest,
                );
            }
        }
        Some(digests)
    }

    pub(crate) fn cache_eligible(&self) -> bool {
        !self.no_cache
            && !is_test_command(self.program, &self.args)
            && !self.evidence_policy.requires_fresh_execution()
    }

    pub(super) fn produced_artifact_words(&self) -> Vec<String> {
        self.produced_artifacts
            .iter()
            .chain(&self.evidence_artifacts)
            .map(|artifact| format!("<workspace>/{}", artifact.path))
            .collect()
    }

    pub(super) fn required_artifact_words(&self) -> Vec<String> {
        self.required_artifacts
            .iter()
            .map(|artifact| format!("<workspace>/{}", artifact.path))
            .collect()
    }

    pub(super) fn required_environment(&self) -> &'static str {
        match self.kind {
            StepKind::Command => "headless",
            StepKind::HostRequired(HostPlatform::LinuxX86_64) => "linux-x86_64",
            StepKind::HostRequired(HostPlatform::MacOsAarch64) => "macos-aarch64",
            StepKind::HostRequired(HostPlatform::UnixDesktop) => "unix-desktop",
            StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "linux-kde-gui",
            StepKind::UiSessionRequired(UiPlatform::MacOs) => "macos-gui",
        }
    }

    pub(crate) fn unavailable_reason(&self) -> Option<String> {
        match self.kind {
            StepKind::Command => None,
            StepKind::HostRequired(platform) => host_unavailable(platform),
            StepKind::UiSessionRequired(platform) => ui_session_unavailable(platform),
        }
    }

    pub(crate) fn configuration_error(&self) -> Option<String> {
        if !self.id.is_valid() {
            return Some(format!(
                "invalid step ID {:?}; expected lowercase machine-safe text",
                self.id.as_str()
            ));
        }
        if let Err(reason) = validate_artifact_declarations(
            &self.produced_artifacts,
            &self.evidence_artifacts,
            &self.required_artifacts,
        ) {
            return Some(format!("invalid workspace artifact declarations: {reason}"));
        }
        if self.evidence_policy.required_capability() == Some("gpu-adapter")
            && !self.env.contains(&("ACACIA_REQUIRE_GPU", "1"))
        {
            return Some(
                "gpu-adapter evidence requires ACACIA_REQUIRE_GPU=1 so unavailability fails"
                    .to_string(),
            );
        }
        if self.evidence_policy.is_libtest() {
            let Some(expected_target) = current_host_triple() else {
                return Some(
                    "exact libtest evidence is unsupported on this unmodeled build host"
                        .to_string(),
                );
            };
            let declared = self
                .env
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case("CARGO_BUILD_TARGET"))
                .map(|(_, value)| *value)
                .collect::<Vec<_>>();
            let workspace_declarations = self
                .workspace_env
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case("CARGO_BUILD_TARGET"))
                .count();
            if declared.as_slice() != [expected_target] || workspace_declarations != 0 {
                return Some(format!(
                    "exact libtest evidence requires one CARGO_BUILD_TARGET={expected_target}; found env {declared:?} and {workspace_declarations} workspace declarations"
                ));
            }
        }
        if self.evidence_policy.is_dotnet_test() {
            let declared = self
                .env
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case("DOTNET_CLI_UI_LANGUAGE"))
                .map(|(_, value)| *value)
                .collect::<Vec<_>>();
            let workspace_declarations = self
                .workspace_env
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case("DOTNET_CLI_UI_LANGUAGE"))
                .count();
            if declared.as_slice() != ["en-US"] || workspace_declarations != 0 {
                return Some(format!(
                    "dotnet test evidence requires one DOTNET_CLI_UI_LANGUAGE=en-US; found env {declared:?} and {workspace_declarations} workspace declarations"
                ));
            }
        }
        let required_artifacts = self
            .required_artifacts
            .iter()
            .map(|artifact| artifact.path)
            .collect::<Vec<_>>();
        let evidence_artifacts = self
            .evidence_artifacts
            .iter()
            .map(|artifact| artifact.path)
            .collect::<Vec<_>>();
        if let Some(reason) = self
            .evidence_policy
            .evidence_artifact_path_error(&evidence_artifacts)
        {
            return Some(format!("invalid evidence policy: {reason}"));
        }
        if let Some(reason) = self
            .evidence_policy
            .artifact_required_path_error(&required_artifacts)
        {
            return Some(format!("invalid evidence policy: {reason}"));
        }
        self.evidence_policy
            .configuration_error(
                self.program,
                &self.args,
                self.produced_artifacts.len(),
                self.required_artifacts.len(),
            )
            .map(|reason| format!("invalid evidence policy: {reason}"))
    }

    pub(crate) fn run(
        &self,
        root: &Path,
        config: &StepRunConfig<'_>,
    ) -> Result<StepReport, String> {
        let started = Instant::now();
        if let Some(reason) = self.configuration_error() {
            return Ok(self.report(
                started.elapsed(),
                StepOutcome::Failed(reason),
                None,
                None,
                None,
            ));
        }
        if let Some(message) = self.unavailable_reason() {
            return Ok(self.report(
                started.elapsed(),
                StepOutcome::Unavailable(message),
                None,
                None,
                None,
            ));
        }
        let required_before = match snapshot_artifact_digests(root, &self.required_artifacts) {
            Ok(digests) => digests,
            Err(reason) => {
                return Ok(self.report(
                    started.elapsed(),
                    StepOutcome::Failed(format!("required artifact is invalid: {reason}")),
                    None,
                    None,
                    None,
                ))
            }
        };
        clear_produced_artifacts(root, &self.produced_artifacts)?;
        clear_produced_artifacts(root, &self.evidence_artifacts)?;
        let log_paths = config
            .log_dir
            .map(|log_dir| step_log_paths(log_dir, config.index, self.id.as_str()));
        let review_path = review::prepare(self, config)?;
        let mut command = Command::new(self.program);
        command.current_dir(root);
        command.args(self.args.iter().map(OsStr::new));
        for (key, value) in &self.env {
            command.env(key, value);
        }
        for (key, relative_path) in &self.workspace_env {
            command.env(key, resolve_workspace_path(root, relative_path)?);
        }
        if let Some((stdout_log, stderr_log)) = &log_paths {
            let stdout = File::create(stdout_log)
                .map_err(|err| format!("create stdout log {}: {err}", stdout_log.display()))?;
            let stderr = File::create(stderr_log)
                .map_err(|err| format!("create stderr log {}: {err}", stderr_log.display()))?;
            command.stdout(Stdio::from(stdout));
            command.stderr(Stdio::from(stderr));
        }
        let execution_deadline = started + config.timeout;
        let mut child = match spawn_isolated_process(&mut command, execution_deadline) {
            Ok(child) => child,
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                return Ok(self.report(
                    started.elapsed(),
                    StepOutcome::TimedOut(config.timeout),
                    log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
                    log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
                    None,
                ));
            }
            Err(error) => {
                return Err(format!(
                    "failed to start '{}': {error} ({})",
                    self.name,
                    self.display_with_timeout(config.timeout)
                ));
            }
        };
        let wait_result = child.wait_until(execution_deadline);
        let status = match wait_result {
            Err(wait_error) => {
                if wait_error.kind() == std::io::ErrorKind::Interrupted {
                    drop(child);
                    return Err(format!(
                        "'{}' was interrupted after its child tree was cleaned: {wait_error}",
                        self.name
                    ));
                }
                let cleanup_error = child.finish().err();
                drop(child);
                return Err(match cleanup_error {
                    Some(cleanup_error) => format!(
                        "failed while waiting for '{}': {wait_error}; cleanup also failed: {cleanup_error}",
                        self.name
                    ),
                    None => format!("failed while waiting for '{}': {wait_error}", self.name),
                });
            }
            Ok(Some(status)) => {
                child
                    .finish()
                    .map_err(|error| format!("failed to clean up '{}': {error}", self.name))?;
                drop(child);
                status
            }
            Ok(None) => {
                child
                    .finish()
                    .map_err(|error| format!("failed to clean up '{}': {error}", self.name))?;
                drop(child);
                return Ok(self.report(
                    started.elapsed(),
                    StepOutcome::TimedOut(config.timeout),
                    log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
                    log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
                    None,
                ));
            }
        };
        let (outcome, evidence) = if status.success() {
            if let Err(reason) =
                required_artifacts_unchanged(root, &self.required_artifacts, &required_before)
            {
                return Ok(self.report(
                    started.elapsed(),
                    StepOutcome::Failed(reason),
                    log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
                    log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
                    None,
                ));
            }
            let invalid = self
                .produced_artifacts
                .iter()
                .chain(&self.evidence_artifacts)
                .find_map(|artifact| validate_output_artifact(root, artifact).err());
            if let Some(reason) = invalid {
                (
                    StepOutcome::Failed(format!("declared artifact was not produced: {reason}")),
                    None,
                )
            } else {
                let logs = read_log(log_paths.as_ref().map(|(path, _)| path.as_path())).and_then(
                    |stdout| {
                        read_log(log_paths.as_ref().map(|(_, path)| path.as_path()))
                            .map(|stderr| (stdout, stderr))
                    },
                );
                let inputs = logs.and_then(|(stdout, stderr)| {
                    read_evidence_artifacts(root, &self.evidence_artifacts)
                        .map(|artifacts| (stdout, stderr, artifacts))
                });
                match inputs {
                    Err(reason) => (
                        StepOutcome::Failed(format!("evidence inputs could not be read: {reason}")),
                        None,
                    ),
                    Ok((stdout, stderr, artifacts)) => {
                        let artifacts = artifacts
                            .iter()
                            .map(|(path, bytes)| EvidenceArtifact {
                                path,
                                bytes: bytes.as_slice(),
                            })
                            .collect::<Vec<_>>();
                        review::qualify(
                            &self.evidence_policy,
                            stdout.as_deref(),
                            stderr.as_deref(),
                            &artifacts,
                            self.produced_artifacts.len(),
                            self.required_artifacts.len(),
                            review_path.as_deref(),
                        )
                    }
                }
            }
        } else {
            let label = exit_status_label(status);
            (StepOutcome::Failed(label), None)
        };
        Ok(self.report(
            started.elapsed(),
            outcome,
            log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
            log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
            evidence,
        ))
    }

    fn report(
        &self,
        duration: Duration,
        outcome: StepOutcome,
        stdout_log: Option<PathBuf>,
        stderr_log: Option<PathBuf>,
        evidence: Option<String>,
    ) -> StepReport {
        StepReport {
            id: self.id.as_str().to_string(),
            name: self.name.to_string(),
            command: self.command_words(),
            evidence_policy: self.evidence_policy.descriptor(),
            evidence,
            duration,
            outcome,
            stdout_log,
            stderr_log,
        }
    }
}

pub(crate) struct StepRunConfig<'a> {
    pub(crate) index: usize,
    pub(crate) timeout: Duration,
    pub(crate) log_dir: Option<&'a Path>,
}
