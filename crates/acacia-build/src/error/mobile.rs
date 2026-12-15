use std::path::PathBuf;
use std::process::ExitStatus;

/// Android and iOS mobile application assembly failures.
#[derive(Debug, thiserror::Error)]
pub enum MobileBundleError {
    #[error("could not find `xcodebuild` on PATH; install Xcode")]
    MissingXcodebuild,

    #[error("target {target} does not produce a mobile application")]
    UnsupportedTarget { target: &'static str },

    #[error("assemble mobile application failed ({status}):\n{stdout}\n{stderr}")]
    AssemblyNonZeroExit {
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },

    #[error("mobile application assembly did not produce {}", path.display())]
    MissingArtifact { path: PathBuf },
}
