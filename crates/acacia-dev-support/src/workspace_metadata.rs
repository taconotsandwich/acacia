use std::path::Path;

use cargo_metadata::{Metadata, MetadataCommand};

use crate::process::{VERIFIER_HELPER_TIMEOUT, run_captured_command};

pub fn workspace_metadata(root: &Path) -> Result<Metadata, String> {
    let mut metadata_command = MetadataCommand::new();
    metadata_command.manifest_path(root.join("Cargo.toml"));
    metadata_command.no_deps();
    let mut command = metadata_command.cargo_command();
    let output = run_captured_command(&mut command, VERIFIER_HELPER_TIMEOUT)
        .map_err(|error| format!("read Cargo workspace metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "read Cargo workspace metadata: cargo metadata failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|error| format!("read Cargo workspace metadata as UTF-8: {error}"))?;
    let json = stdout
        .lines()
        .find(|line| line.starts_with('{'))
        .ok_or_else(|| "read Cargo workspace metadata: output contained no JSON".to_owned())?;
    MetadataCommand::parse(json).map_err(|error| format!("read Cargo workspace metadata: {error}"))
}
