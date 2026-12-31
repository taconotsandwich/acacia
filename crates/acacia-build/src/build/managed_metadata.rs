use std::path::{Path, PathBuf};

use acacia_paths::ManagedToolSource;
use acacia_scripting_build::WHOLE_ENGINE;

use super::BuildError;
use super::dotnet_output::DotnetOutput;

pub(super) const RUNTIME_METADATA_ARTIFACTS: [&str; 2] = ["field_map.bin", "behavior_manifest.json"];
pub(super) const BUILD_METADATA_ARTIFACTS: [&str; 5] = [
    "script_fields.rs",
    "data_manifest.json",
    "descriptor_manifest.json",
    "behavior_task_manifest.json",
    "zone_schema_manifest.json",
];

pub(super) fn reset_metadata_assembly_list(path: &Path) -> Result<(), BuildError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Extract the shipped metadata of the assemblies in `assembly_list` with `weaver_dll`.
///
/// A checkout's weaver lies in the whole engine's output root, which any build
/// of the checkout may write, so its run holds that root's lock as a build
/// does. A prebuilt weaver is never written.
pub(super) fn emit_script_metadata(
    ctx: &super::BuildContext,
    weaver_dll: &Path,
    assembly_list: &Path,
    rust_output_dir: &Path,
    binary_output_dir: &Path,
) -> Result<Vec<PathBuf>, BuildError> {
    if !weaver_dll.is_file() {
        return Err(crate::error::ManagedBuildError::WeaverNotFound {
            path: weaver_dll.to_path_buf(),
        }
        .into());
    }

    let assemblies = acacia_scripting_build::read_metadata_assembly_list(assembly_list)
        .map_err(crate::error::ManagedBuildError::MetadataAssemblyList)?;
    std::fs::create_dir_all(rust_output_dir)?;
    std::fs::create_dir_all(binary_output_dir)?;

    let _weaver_output = (ctx.managed_tool_source == ManagedToolSource::Checkout)
        .then(|| DotnetOutput::acquire(ctx, &WHOLE_ENGINE))
        .transpose()?;
    let dotnet = super::dotnet_sdk(ctx)?;
    let mut command = dotnet.command_in(binary_output_dir);
    command.arg(weaver_dll).arg("--metadata");
    for assembly in &assemblies {
        command.arg("--assembly").arg(assembly);
    }
    command
        .arg("--rust-output-dir")
        .arg(rust_output_dir)
        .arg("--binary-output-dir")
        .arg(binary_output_dir);

    let output = ctx.run_command(&mut command, "Acacia.Weaver metadata extraction")?;
    if !output.status.success() {
        return Err(crate::error::ManagedBuildError::WeaverNonZeroExit {
            status: output.status,
            stdout: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }
        .into());
    }

    require_metadata_output(&rust_output_dir.join("script_fields.rs"))?;
    for artifact in [
        "field_map.bin",
        "behavior_manifest.json",
        "data_manifest.json",
        "descriptor_manifest.json",
        "behavior_task_manifest.json",
        "zone_schema_manifest.json",
    ] {
        require_metadata_output(&binary_output_dir.join(artifact))?;
    }
    Ok(assemblies)
}

fn require_metadata_output(path: &Path) -> Result<(), BuildError> {
    if path.is_file() {
        return Ok(());
    }
    Err(crate::error::ManagedBuildError::MissingWeaverOutput {
        path: path.to_path_buf(),
    }
    .into())
}
