use std::path::Path;

use super::managed_msbuild::msbuild_property_arg;
use super::managed_source_generator::inject_source_generator_targets;
use super::{workspace_root, CliError};

pub(super) fn run_field_scanner_if_assembly_exists(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    run_field_scanner(csproj, output_dir, field_scan_output_dir, false)
}

pub(super) fn run_field_scanner_required(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    run_field_scanner(csproj, output_dir, field_scan_output_dir, true)
}

fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    required: bool,
) -> Result<(), CliError> {
    let assembly_name = managed_assembly_name(csproj);
    let assembly = output_dir.join(format!("{assembly_name}.dll"));
    if !assembly.exists() {
        if required {
            return Err(CliError::Other(format!(
                "compiled script assembly {} was not found",
                assembly.display()
            )));
        }
        return Ok(());
    }

    std::fs::create_dir_all(field_scan_output_dir)?;
    let assembly_arg = assembly.canonicalize().map_err(|e| {
        CliError::Other(format!(
            "failed to resolve script assembly {}: {e}",
            assembly.display()
        ))
    })?;
    let field_scan_output_arg = field_scan_output_dir.canonicalize().map_err(|e| {
        CliError::Other(format!(
            "failed to resolve field scanner output directory {}: {e}",
            field_scan_output_dir.display()
        ))
    })?;
    let bin_output_arg = output_dir.canonicalize().map_err(|e| {
        CliError::Other(format!(
            "failed to resolve script output directory {}: {e}",
            output_dir.display()
        ))
    })?;
    let scanner_project = workspace_root().join("dotnet/Acacia/FieldScanner/FieldScanner.csproj");
    let output = std::process::Command::new("dotnet")
        .arg("run")
        .arg("--project")
        .arg(&scanner_project)
        .arg("--")
        .arg("--assembly")
        .arg(&assembly_arg)
        .arg("--rust-output")
        .arg(&field_scan_output_arg)
        .arg("--bin-output")
        .arg(&bin_output_arg)
        .output()
        .map_err(|e| CliError::Other(format!("failed to run Acacia.FieldScanner: {e}")))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    Err(CliError::Other(format!(
        "Acacia.FieldScanner failed: stdout: {}\nstderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Generate the paired script metadata for a NativeAOT build.
///
/// The NativeAOT publish only emits the native shared library into
/// `output_dir`; the IL assembly that `Acacia.FieldScanner` reflects over lives
/// transiently in the project's redirected `obj` tree and never alongside its
/// `Acacia.Engine` dependency. Rather than guess the obj sub-path
/// (configuration/TFM/RID-dependent), do a lightweight CoreCLR `dotnet build`
/// of the same csproj into a temp directory -- exactly what
/// `build_coreclr_project` does for the dev profile -- which produces an IL
/// `GameAssembly.dll` next to `Acacia.Engine.dll`, then point the scanner at it
/// with `--bin-output` set to `output_dir` so `field_map.bin` and
/// `behavior_manifest.json` land where `step_link` stages them.
pub(super) fn generate_field_map_for_nativeaot(
    csproj: &Path,
    output_dir: &Path,
    il_build_dir: &Path,
    field_scan_output_dir: &Path,
    package_defines: &str,
) -> Result<(), CliError> {
    generate_field_map_from_debug_il(
        csproj,
        output_dir,
        il_build_dir,
        field_scan_output_dir,
        package_defines,
    )
}

pub(super) fn generate_field_map_from_debug_il(
    csproj: &Path,
    output_dir: &Path,
    il_build_dir: &Path,
    field_scan_output_dir: &Path,
    package_defines: &str,
) -> Result<(), CliError> {
    if il_build_dir.exists() {
        std::fs::remove_dir_all(il_build_dir)?;
    }
    std::fs::create_dir_all(il_build_dir)?;

    let injected_targets = inject_source_generator_targets(csproj)?;

    let mut command = std::process::Command::new("dotnet");
    command
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg("Debug")
        .arg("-o")
        .arg(il_build_dir);
    if !package_defines.is_empty() {
        command.arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ));
    }
    let build_status = command.output();

    let _ = injected_targets.cleanup();

    let output =
        build_status.map_err(|e| CliError::Other(format!("failed to run dotnet build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet build (field map IL) failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner(csproj, il_build_dir, field_scan_output_dir, true)?;
    copy_generated_script_metadata(il_build_dir, output_dir)
}

pub(super) fn copy_generated_script_metadata(
    generated_dir: &Path,
    output_dir: &Path,
) -> Result<(), CliError> {
    const ARTIFACTS: [&str; 2] = ["field_map.bin", "behavior_manifest.json"];
    for artifact in ARTIFACTS {
        let generated = generated_dir.join(artifact);
        if !generated.exists() {
            return Err(CliError::Other(format!(
                "Acacia.FieldScanner did not produce {}",
                generated.display()
            )));
        }
    }
    for artifact in ARTIFACTS {
        let generated = generated_dir.join(artifact);
        std::fs::copy(&generated, output_dir.join(artifact))?;
    }
    Ok(())
}

pub(super) fn managed_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}
