use std::{
    ffi::OsStr,
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use wait_timeout::ChildExt;

use crate::{
    process_helpers::{exit_status_label, step_log_paths},
    ui_session::ui_session_unavailable,
};

use super::report::{StepOutcome, StepReport};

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
    pub(crate) name: &'static str,
    pub(crate) program: &'static str,
    pub(crate) args: Vec<&'static str>,
    pub(crate) env: Vec<(&'static str, &'static str)>,
    pub(crate) kind: StepKind,
    pub(crate) timeout: Duration,
    // Steps that depend on a GPU adapter or a live window must re-run every time;
    // same-tree caching would wrongly skip them.
    pub(crate) no_cache: bool,
}

impl Step {
    pub(crate) fn command(
        name: &'static str,
        program: &'static str,
        args: Vec<&'static str>,
    ) -> Self {
        Self {
            name,
            program,
            args,
            env: Vec::new(),
            kind: StepKind::Command,
            timeout: Duration::from_secs(120),
            no_cache: false,
        }
    }

    pub(super) fn ui(
        name: &'static str,
        platform: UiPlatform,
        program: &'static str,
        args: Vec<&'static str>,
    ) -> Self {
        Self {
            name,
            program,
            args,
            env: Vec::new(),
            kind: StepKind::UiSessionRequired(platform),
            timeout: Duration::from_secs(120),
            no_cache: false,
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

    pub(super) fn with_env(mut self, key: &'static str, value: &'static str) -> Self {
        self.env.push((key, value));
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
        words.push(self.program.to_string());
        words.extend(self.args.iter().map(|arg| (*arg).to_string()));
        words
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

    pub(crate) fn run(
        &self,
        root: &Path,
        config: &StepRunConfig<'_>,
    ) -> Result<StepReport, String> {
        let started = Instant::now();
        if let Some(message) = self.unavailable_reason() {
            return Ok(StepReport {
                name: self.name.to_string(),
                command: self.command_words(),
                duration: started.elapsed(),
                outcome: StepOutcome::Unavailable(message),
                stdout_log: None,
                stderr_log: None,
            });
        }
        let log_paths = config
            .log_dir
            .map(|log_dir| step_log_paths(log_dir, config.index, self.name));
        let mut command = Command::new(self.program);
        command.current_dir(root);
        command.args(self.args.iter().map(OsStr::new));
        for (key, value) in &self.env {
            command.env(key, value);
        }
        if let Some((stdout_log, stderr_log)) = &log_paths {
            let stdout = File::create(stdout_log)
                .map_err(|err| format!("create stdout log {}: {err}", stdout_log.display()))?;
            let stderr = File::create(stderr_log)
                .map_err(|err| format!("create stderr log {}: {err}", stderr_log.display()))?;
            command.stdout(Stdio::from(stdout));
            command.stderr(Stdio::from(stderr));
        }
        isolate_process_group(&mut command);
        let mut child = command.spawn().map_err(|err| {
            format!(
                "failed to start '{}': {err} ({})",
                self.name,
                self.display_with_timeout(config.timeout)
            )
        })?;
        let wait_result = child.wait_timeout(config.timeout);
        let status = match wait_result {
            Err(err) => {
                terminate_process_group(&mut child);
                return Err(format!("failed while waiting for '{}': {err}", self.name));
            }
            Ok(Some(status)) => status,
            Ok(None) => {
                terminate_process_group(&mut child);
                return Ok(StepReport {
                    name: self.name.to_string(),
                    command: self.command_words(),
                    duration: started.elapsed(),
                    outcome: StepOutcome::TimedOut(config.timeout),
                    stdout_log: log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
                    stderr_log: log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
                });
            }
        };
        let outcome = if status.success() {
            StepOutcome::Passed
        } else {
            let label = exit_status_label(status);
            terminate_process_group(&mut child);
            StepOutcome::Failed(label)
        };
        Ok(StepReport {
            name: self.name.to_string(),
            command: self.command_words(),
            duration: started.elapsed(),
            outcome,
            stdout_log: log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
            stderr_log: log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
        })
    }
}

pub(super) fn isolate_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = command;
    }
}

pub(super) fn terminate_process_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let process_group = -(child.id() as i32);
        // SAFETY: the child was spawned as the leader of a fresh process group.
        unsafe {
            libc::kill(process_group, libc::SIGKILL);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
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
