use std::path::Path;

use super::artifact::{validate_artifact, WorkspaceArtifact};
use super::step::HostPlatform;

pub(super) fn read_log(path: Option<&Path>) -> Result<Option<String>, String> {
    path.map(|path| {
        std::fs::read(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|error| format!("read verifier log {}: {error}", path.display()))
    })
    .transpose()
}

pub(super) fn read_evidence_artifacts(
    root: &Path,
    artifacts: &[WorkspaceArtifact],
) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    artifacts
        .iter()
        .map(|artifact| {
            let path = validate_artifact(root, artifact)?;
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("read evidence artifact {}: {error}", path.display()))?;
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
