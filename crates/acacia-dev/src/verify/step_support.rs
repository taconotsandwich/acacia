use std::{path::Path, process::Stdio};

use super::artifact::{read_output_artifact, RetainedFile, WorkspaceArtifact};
use super::step::HostPlatform;

pub(super) struct StepLogFiles {
    stdout: RetainedFile,
    stderr: RetainedFile,
}

impl StepLogFiles {
    pub(super) fn create(stdout_path: &Path, stderr_path: &Path) -> Result<Self, String> {
        Ok(Self {
            stdout: RetainedFile::create(stdout_path)?,
            stderr: RetainedFile::create(stderr_path)?,
        })
    }

    pub(super) fn stdio(&self) -> Result<(Stdio, Stdio), String> {
        Ok((
            Stdio::from(self.stdout.try_clone("stdout log")?),
            Stdio::from(self.stderr.try_clone("stderr log")?),
        ))
    }

    pub(super) fn read(&mut self) -> Result<(Option<String>, Option<String>), String> {
        let stdout = self.stdout.read_stable("stdout log")?;
        let stderr = self.stderr.read_stable("stderr log")?;
        Ok((
            Some(String::from_utf8_lossy(&stdout).into_owned()),
            Some(String::from_utf8_lossy(&stderr).into_owned()),
        ))
    }
}

pub(super) fn read_evidence_artifacts(
    root: &Path,
    artifacts: &[WorkspaceArtifact],
) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    artifacts
        .iter()
        .map(|artifact| {
            let bytes = read_output_artifact(root, artifact)?;
            Ok((artifact.path, bytes))
        })
        .collect()
}

pub(super) fn host_unavailable(platform: HostPlatform) -> Option<String> {
    match platform {
        HostPlatform::LinuxX86_64
            if cfg!(all(
                target_os = "linux",
                target_arch = "x86_64",
                target_env = "gnu"
            )) =>
        {
            None
        }
        HostPlatform::LinuxX86_64 => Some(format!(
            "requires an x86_64 GNU/Linux host; current host is {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
        HostPlatform::MacOsAarch64
            if cfg!(all(target_os = "macos", target_arch = "aarch64")) =>
        {
            None
        }
        HostPlatform::MacOsAarch64 => Some(format!(
            "requires an Apple Silicon macOS host; current host is {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
        HostPlatform::WindowsX86_64
            if cfg!(all(
                target_os = "windows",
                target_arch = "x86_64",
                target_env = "msvc"
            )) =>
        {
            None
        }
        HostPlatform::WindowsX86_64 => Some(format!(
            "requires an x86_64 MSVC Windows host; current host is {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
        HostPlatform::UnixDesktop
            if cfg!(any(
                all(target_os = "macos", target_arch = "aarch64"),
                all(
                    target_os = "linux",
                    target_arch = "x86_64",
                    target_env = "gnu"
                )
            )) =>
        {
            None
        }
        HostPlatform::UnixDesktop => Some(format!(
            "requires an Apple Silicon macOS or x86_64 GNU/Linux desktop host; current host is {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
    }
}
