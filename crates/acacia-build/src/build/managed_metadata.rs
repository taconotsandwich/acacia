use std::path::{Path, PathBuf};

use super::CliError;

pub(super) const RUNTIME_METADATA_ARTIFACTS: [&str; 2] = ["field_map.bin", "behavior_manifest.json"];
pub(super) const BUILD_METADATA_ARTIFACTS: [&str; 5] = [
    "script_fields.rs",
    "data_manifest.json",
    "descriptor_manifest.json",
    "behavior_task_manifest.json",
    "zone_schema_manifest.json",
];

pub(super) fn reset_metadata_assembly_list(path: &Path) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

pub(super) fn emit_script_metadata(
    ctx: &super::BuildContext,
    weaver_dll: &Path,
    assembly_lists: &[PathBuf],
    rust_output_dir: &Path,
    binary_output_dir: &Path,
) -> Result<Vec<PathBuf>, CliError> {
    if !weaver_dll.is_file() {
        return Err(CliError::Other(format!(
            "Acacia.Weaver metadata tool was not found at {}",
            weaver_dll.display()
        )));
    }

    let assemblies = load_metadata_assemblies(assembly_lists)?;
    std::fs::create_dir_all(rust_output_dir)?;
    std::fs::create_dir_all(binary_output_dir)?;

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
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "Acacia.Weaver metadata extraction failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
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

pub(super) fn load_metadata_assemblies(assembly_lists: &[PathBuf]) -> Result<Vec<PathBuf>, CliError> {
    if assembly_lists.is_empty() {
        return Err(CliError::Other(
            "managed build produced no metadata assembly list".to_string(),
        ));
    }

    let mut assemblies = Vec::new();
    for list in assembly_lists {
        let text = std::fs::read_to_string(list).map_err(|error| {
            CliError::Other(format!(
                "managed build did not produce metadata assembly list {}: {error}",
                list.display()
            ))
        })?;
        for raw in text.lines() {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let path = PathBuf::from(trimmed);
            if path.extension().and_then(|value| value.to_str()) != Some("dll") {
                return Err(CliError::Other(format!(
                    "metadata assembly list {} contains a non-DLL path: {}",
                    list.display(),
                    path.display()
                )));
            }
            let canonical = path.canonicalize().map_err(|error| {
                CliError::Other(format!(
                    "metadata assembly {} from {} is unavailable: {error}",
                    path.display(),
                    list.display()
                ))
            })?;
            assemblies.push(canonical);
        }
    }
    assemblies.sort();
    assemblies.dedup();
    if assemblies.is_empty() {
        return Err(CliError::Other(
            "managed build metadata assembly lists were empty".to_string(),
        ));
    }
    Ok(assemblies)
}

fn require_metadata_output(path: &Path) -> Result<(), CliError> {
    if path.is_file() {
        return Ok(());
    }
    Err(CliError::Other(format!(
        "Acacia.Weaver metadata extraction did not produce {}",
        path.display()
    )))
}
