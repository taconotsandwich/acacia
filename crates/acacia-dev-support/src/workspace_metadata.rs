use std::{fmt, io, path::Path, process::ExitStatus};

use cargo_metadata::{Metadata, MetadataCommand};

use crate::process::{VERIFIER_HELPER_TIMEOUT, run_captured_command};

#[derive(Debug)]
pub enum WorkspaceMetadataError {
    Run { source: io::Error },
    CargoMetadataNonZeroExit { status: ExitStatus, stderr: String },
    InvalidUtf8 { source: std::str::Utf8Error },
    MissingJson,
    Parse { source: cargo_metadata::Error },
}

impl fmt::Display for WorkspaceMetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run { source } => write!(f, "read Cargo workspace metadata: {source}"),
            Self::CargoMetadataNonZeroExit { status, stderr } => {
                write!(
                    f,
                    "read Cargo workspace metadata: cargo metadata failed with {status}: {stderr}"
                )
            }
            Self::InvalidUtf8 { source } => write!(f, "read Cargo workspace metadata as UTF-8: {source}"),
            Self::MissingJson => f.write_str("read Cargo workspace metadata: output contained no JSON"),
            Self::Parse { source } => write!(f, "read Cargo workspace metadata: {source}"),
        }
    }
}

impl std::error::Error for WorkspaceMetadataError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Run { source } => Some(source),
            Self::InvalidUtf8 { source } => Some(source),
            Self::Parse { source } => Some(source),
            Self::CargoMetadataNonZeroExit { .. } | Self::MissingJson => None,
        }
    }
}

pub fn workspace_metadata(root: &Path) -> Result<Metadata, WorkspaceMetadataError> {
    let mut metadata_command = MetadataCommand::new();
    metadata_command.manifest_path(root.join("Cargo.toml"));
    metadata_command.no_deps();
    let mut command = metadata_command.cargo_command();
    let output = run_captured_command(&mut command, VERIFIER_HELPER_TIMEOUT)
        .map_err(|source| WorkspaceMetadataError::Run { source })?;
    if !output.status.success() {
        return Err(WorkspaceMetadataError::CargoMetadataNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let stdout =
        std::str::from_utf8(&output.stdout).map_err(|source| WorkspaceMetadataError::InvalidUtf8 { source })?;
    let json = stdout
        .lines()
        .find(|line| line.starts_with('{'))
        .ok_or(WorkspaceMetadataError::MissingJson)?;
    MetadataCommand::parse(json).map_err(|source| WorkspaceMetadataError::Parse { source })
}
