use std::{
    collections::BTreeMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use crate::process::spawn_isolated_process;
use crate::process_helpers::{exit_status_label, step_log_paths};
use crate::workspace_artifacts::{resolve_workspace_path, validate_artifact_content, ArtifactKind};

use super::{
    artifact::{clear_produced_artifacts, prepare_artifact_parents, WorkspaceArtifact},
    cache::file_digest,
    evidence::{is_test_command, EvidencePolicy, ModeledHostScope, StepId},
    report::{StepOutcome, StepReport},
    step_support::StepLogFiles,
};

// The default budget only has to tell a slow step from a hung one. A step's
// wall clock includes everything it waits on, cargo's artifact-directory lock
// above all, so a bound sized to the work itself turns contention between
// neighbouring steps into a spurious failure. Twelve minutes twenty leaves that
// headroom and still kills a genuine hang.
const DEFAULT_STEP_TIMEOUT: Duration = Duration::from_secs(12 * 60 + 20);

mod completion;
mod configuration;
mod environment;
mod nextest;
mod review;
mod scheduling;
pub(crate) use scheduling::StepResource;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StepKind {
    Command,
    HostRequired(HostPlatform),
    UiSessionRequired(UiPlatform),
}

impl StepKind {
    /// The modeled hosts a step of this kind can run on, or `None` when it can
    /// run on any of them.
    ///
    /// This is the one answer to "where does this step run": it narrows the
    /// step's libtest expectations below, and anything else asking the same
    /// question reads it here rather than restating the mapping.
    pub(crate) fn modeled_host_scope(&self) -> Option<ModeledHostScope> {
        match self {
            Self::Command => None,
            Self::HostRequired(HostPlatform::LinuxX86_64)
            | Self::UiSessionRequired(UiPlatform::LinuxKde) => Some(ModeledHostScope::LinuxX86_64),
            Self::HostRequired(HostPlatform::MacOsAarch64)
            | Self::UiSessionRequired(UiPlatform::MacOs) => Some(ModeledHostScope::MacosAarch64),
            Self::HostRequired(HostPlatform::UnixDesktop) => Some(ModeledHostScope::UnixDesktop),
        }
    }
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
    pub(crate) removed_env: Vec<&'static str>,
    pub(crate) workspace_env: Vec<(&'static str, &'static str)>,
    pub(crate) produced_artifacts: Vec<WorkspaceArtifact>,
    pub(crate) evidence_artifacts: Vec<WorkspaceArtifact>,
    pub(crate) required_artifacts: Vec<WorkspaceArtifact>,
    pub(crate) dependencies: Vec<&'static str>,
    pub(crate) exclusive_resources: Vec<StepResource>,
    pub(crate) kind: StepKind,
    pub(crate) evidence_policy: EvidencePolicy,
    pub(crate) timeout: Duration,
    // GPU or live-window steps must re-run because same-tree caching would skip them.
    pub(crate) no_cache: bool,
    pub(crate) disposable_source: bool,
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
            removed_env: Vec::new(),
            workspace_env: Vec::new(),
            produced_artifacts: Vec::new(),
            evidence_artifacts: Vec::new(),
            required_artifacts: Vec::new(),
            dependencies: Vec::new(),
            exclusive_resources: Vec::new(),
            kind: StepKind::Command,
            evidence_policy: EvidencePolicy::MaintenanceCommand,
            timeout: DEFAULT_STEP_TIMEOUT,
            no_cache: false,
            disposable_source: false,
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
            removed_env: Vec::new(),
            workspace_env: Vec::new(),
            produced_artifacts: Vec::new(),
            evidence_artifacts: Vec::new(),
            required_artifacts: Vec::new(),
            dependencies: Vec::new(),
            exclusive_resources: Vec::new(),
            kind: StepKind::UiSessionRequired(platform),
            evidence_policy: EvidencePolicy::MaintenanceCommand,
            timeout: DEFAULT_STEP_TIMEOUT,
            no_cache: true,
            disposable_source: false,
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

    pub(crate) fn in_disposable_source(mut self) -> Self {
        self.disposable_source = true;
        // Every run must verify the installed cargo-hack pin before manifest edits.
        self.no_cache = true;
        self
    }

    pub(crate) fn with_evidence(mut self, evidence_policy: EvidencePolicy) -> Self {
        self.evidence_policy = evidence_policy;
        self.retain_evidence_for_kind();
        // Host tests share the host artifact tree that run, check and clippy
        // steps build into; an inherited target would split them off into
        // `target/<triple>`. The evidence checks where the executables ran from.
        if self.builds_host_tests() && !self.removed_env.contains(&"CARGO_BUILD_TARGET") {
            self.removed_env.push("CARGO_BUILD_TARGET");
        }
        self
    }

    pub(crate) fn builds_host_tests(&self) -> bool {
        self.program == "cargo"
            && (self.evidence_policy.is_libtest() || self.evidence_policy.is_acceptance_artifact())
    }

    pub(crate) fn with_artifact_evidence(self) -> Self {
        let evidence = EvidencePolicy::artifact_inspection(self.program, self.args.clone());
        self.with_evidence(evidence)
    }

    fn retain_evidence_for_kind(&mut self) {
        let Some(scope) = self.kind.modeled_host_scope() else {
            return;
        };
        self.evidence_policy.retain_libtest_hosts(scope);
    }

    pub(crate) fn with_env(mut self, key: &'static str, value: &'static str) -> Self {
        self.env.push((key, value));
        self
    }

    pub(crate) fn requires_target_device(&self) -> bool {
        self.env
            .iter()
            .any(|(key, value)| *key == "ACACIA_REQUIRE_TARGET_DEVICE" && *value == "1")
    }

    pub(crate) fn without_env(mut self, key: &'static str) -> Self {
        self.removed_env.push(key);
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

    pub(crate) fn with_timeout(mut self, timeout: Duration) -> Self {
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

    pub(crate) fn command_words(&self) -> Vec<String> {
        let mut words = Vec::new();
        for (key, value) in &self.env {
            words.push(format!("{key}={value}"));
        }
        for key in &self.removed_env {
            words.push(format!("{key}=<unset>"));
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
            self.dependencies
                .iter()
                .map(|dependency| format!("after={dependency}")),
        );
        fields.extend(
            self.scheduling_resources()
                .into_iter()
                .map(|resource| format!("exclusive_resource={}", resource.name())),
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
        fields.push(format!("disposable_source={}", self.disposable_source));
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
                let path = validate_artifact_content(
                    root,
                    artifact.path,
                    artifact.kind,
                    role != "required",
                )
                .ok()?;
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

    pub(crate) fn configuration_error(&self) -> Option<String> {
        configuration::error(self)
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
        let required_before = match self.validate_required_artifacts_and_capability(root) {
            Ok(digests) => digests,
            Err(outcome) => return Ok(self.report(started.elapsed(), outcome, None, None, None)),
        };
        clear_produced_artifacts(root, &self.produced_artifacts)?;
        clear_produced_artifacts(root, &self.evidence_artifacts)?;
        prepare_artifact_parents(root, &self.evidence_artifacts)?;
        let log_paths = config
            .log_dir
            .map(|log_dir| step_log_paths(log_dir, config.index, self.id.as_str()));
        let mut command = self.create_command(root)?;
        let nextest = if self.evidence_policy.uses_nextest() {
            match nextest::NextestRun::prepare(self, root, config, started) {
                Ok(run) => Some(run),
                Err(_) if started.elapsed() >= config.timeout => {
                    return Ok(self.report(
                        started.elapsed(),
                        StepOutcome::TimedOut(config.timeout),
                        None,
                        None,
                        None,
                    ));
                }
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        if let Some(run) = &nextest {
            run.configure(&mut command, self, "run");
        } else {
            command.args(self.args.iter().map(OsStr::new));
        }
        let mut log_files = match &log_paths {
            Some((stdout_log, stderr_log)) => Some(StepLogFiles::create(stdout_log, stderr_log)?),
            None => None,
        };
        if let Some(log_files) = &log_files {
            let (stdout, stderr) = log_files.stdio()?;
            command.stdout(stdout);
            command.stderr(stderr);
        }
        // Owned by the verifier, outliving its contained child tree on every exit.
        let snapshot = if self.disposable_source {
            let run = |command: &mut Command| {
                crate::process::run_captured_command(
                    command,
                    None,
                    config.timeout.saturating_sub(started.elapsed()),
                )
            };
            crate::cargo_hack::require_version(root, run)?;
            let snapshot = crate::cargo_hack::SourceSnapshot::prepare(root, run)?;
            snapshot.configure_check(&mut command);
            Some(snapshot)
        } else {
            None
        };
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
        let process_failure = (!status.success()).then(|| exit_status_label(status));
        if let Some(snapshot) = snapshot {
            snapshot.finish(status.success())?;
        }
        let (outcome, evidence) = completion::assess(
            self,
            root,
            status.success(),
            process_failure.as_deref(),
            log_files.as_mut(),
            completion::ArtifactInputs {
                required_before: &required_before,
                nextest: nextest.as_ref(),
            },
        );
        let evidence = evidence.map(|detail| match &nextest {
            Some(run) if config.log_dir.is_some() => {
                format!("{detail}; reports={}", run.directory().display())
            }
            _ => detail,
        });
        Ok(self.report(
            started.elapsed(),
            outcome,
            log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
            log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
            evidence,
        ))
    }

    fn create_command(&self, root: &Path) -> Result<Command, String> {
        let mut command = Command::new(self.program);
        command.current_dir(root);
        for key in &self.removed_env {
            command.env_remove(key);
        }
        for (key, value) in &self.env {
            command.env(key, value);
        }
        for (key, relative_path) in &self.workspace_env {
            command.env(key, resolve_workspace_path(root, relative_path)?);
        }
        Ok(command)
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
            optional_capability: self.requires_target_device(),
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
