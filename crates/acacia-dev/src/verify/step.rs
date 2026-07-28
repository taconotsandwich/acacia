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
        snapshot_artifact_digests, validate_artifact, ArtifactKind, WorkspaceArtifact,
    },
    cache::file_digest,
    evidence::{EvidencePolicy, StepId},
    process::spawn_isolated_process,
    report::{StepOutcome, StepReport},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StepKind {
    Command,
    HostRequired(HostPlatform),
    UiSessionRequired(UiPlatform),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HostPlatform {
    LinuxX86_64,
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
    pub(crate) required_artifacts: Vec<WorkspaceArtifact>,
    pub(crate) kind: StepKind,
    pub(crate) evidence_policy: EvidencePolicy,
    pub(crate) timeout: Duration,
    // Steps that depend on a GPU adapter or a live window must re-run every time;
    // same-tree caching would wrongly skip them.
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
            required_artifacts: Vec::new(),
            kind: StepKind::UiSessionRequired(platform),
            evidence_policy: EvidencePolicy::MaintenanceCommand,
            timeout: Duration::from_secs(120),
            no_cache: true,
        }
    }

    pub(crate) fn requiring_host(mut self, platform: HostPlatform) -> Self {
        self.kind = StepKind::HostRequired(platform);
        self
    }

    pub(crate) fn no_cache(mut self) -> Self {
        self.no_cache = true;
        self
    }

    pub(crate) fn with_evidence(mut self, evidence_policy: EvidencePolicy) -> Self {
        self.evidence_policy = evidence_policy;
        self
    }

    pub(super) fn with_env(mut self, key: &'static str, value: &'static str) -> Self {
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

    pub(crate) fn fingerprint_salt(&self) -> String {
        let mut fields = self.command_words();
        fields.push(format!("step_id={}", self.id.as_str()));
        fields.push(format!("evidence={}", self.evidence_policy.descriptor()));
        fields.extend(
            self.produced_artifacts.iter().map(|artifact| {
                format!("produces:{:?}=<workspace>/{}", artifact.kind, artifact.path)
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
            ("required", self.required_artifacts.as_slice()),
        ] {
            for artifact in artifacts {
                let path = validate_artifact(root, artifact).ok()?;
                let digest = file_digest(root, &path)?;
                digests.insert(
                    format!("{role}:{:?}:{}", artifact.kind, artifact.path),
                    digest,
                );
            }
        }
        Some(digests)
    }

    pub(super) fn cache_eligible(&self) -> bool {
        !self.no_cache
    }

    pub(super) fn produced_artifact_words(&self) -> Vec<String> {
        self.produced_artifacts
            .iter()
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
        if self.evidence_policy.required_capability() == Some("gpu-adapter")
            && !self.env.contains(&("ACACIA_REQUIRE_GPU", "1"))
        {
            return Some(
                "gpu-adapter evidence requires ACACIA_REQUIRE_GPU=1 so unavailability fails"
                    .to_string(),
            );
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
        let log_paths = config
            .log_dir
            .map(|log_dir| step_log_paths(log_dir, config.index, self.id.as_str()));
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
                .find_map(|artifact| validate_artifact(root, artifact).err());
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
                match logs {
                    Err(reason) => (
                        StepOutcome::Failed(format!("evidence logs could not be read: {reason}")),
                        None,
                    ),
                    Ok((stdout, stderr)) => match self.evidence_policy.qualify(
                        stdout.as_deref(),
                        stderr.as_deref(),
                        self.produced_artifacts.len(),
                        self.required_artifacts.len(),
                    ) {
                        Ok(detail) => (StepOutcome::Passed, Some(detail)),
                        Err(reason) => (
                            StepOutcome::Failed(format!("evidence did not qualify: {reason}")),
                            None,
                        ),
                    },
                }
            }
        } else {
            let label = exit_status_label(status);
            terminate_process_group(&mut child);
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

fn read_log(path: Option<&Path>) -> Result<Option<String>, String> {
    path.map(|path| {
        std::fs::read(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|error| format!("read verifier log {}: {error}", path.display()))
    })
    .transpose()
}

fn host_unavailable(platform: HostPlatform) -> Option<String> {
    match platform {
        HostPlatform::LinuxX86_64 if cfg!(all(target_os = "linux", target_arch = "x86_64")) => None,
        HostPlatform::LinuxX86_64 => Some(format!(
            "requires an x86_64 Linux host; current host is {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
    }
}

pub(crate) struct StepRunConfig<'a> {
    pub(crate) index: usize,
    pub(crate) timeout: Duration,
    pub(crate) log_dir: Option<&'a Path>,
}
