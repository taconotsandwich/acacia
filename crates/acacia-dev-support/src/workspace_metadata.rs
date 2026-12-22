use std::{io, path::Path, process::ExitStatus};

use cargo_metadata::{Metadata, MetadataCommand};

use crate::process::{VERIFIER_HELPER_TIMEOUT, run_captured_command};

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceMetadataError {
    #[error("read Cargo workspace metadata: {source}")]
    Spawn {
        #[source]
        source: io::Error,
    },
    #[error("read Cargo workspace metadata: cargo metadata failed with {status}: {stderr}")]
    NonZeroExit { status: ExitStatus, stderr: String },
    #[error("read Cargo workspace metadata as UTF-8: {source}")]
    InvalidUtf8 {
        #[source]
        source: std::str::Utf8Error,
    },
    #[error("read Cargo workspace metadata: output contained no JSON")]
    MissingJson,
    #[error("read Cargo workspace metadata: {source}")]
    Parse {
        #[source]
        source: cargo_metadata::Error,
    },
}

pub fn workspace_metadata(root: &Path) -> Result<Metadata, WorkspaceMetadataError> {
    let mut metadata_command = MetadataCommand::new();
    metadata_command.manifest_path(root.join("Cargo.toml"));
    metadata_command.no_deps();
    let mut command = metadata_command.cargo_command();
    let output = run_captured_command(&mut command, VERIFIER_HELPER_TIMEOUT)
        .map_err(|source| WorkspaceMetadataError::Spawn { source })?;
    if !output.status.success() {
        return Err(WorkspaceMetadataError::NonZeroExit {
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
