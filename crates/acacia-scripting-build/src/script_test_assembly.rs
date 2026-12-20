//! Stages the shared C# test fixture (`ScriptTestAssembly`) and extracts its
//! Weaver metadata under the workspace's engine output root lock.

use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::{DotnetOutputError, DotnetSdkError, WHOLE_ENGINE, ensure_pinned_dotnet_sdk, lock_engine_output_root};

const FIXTURE_RELATIVE_DIR: &str = "crates/acacia-script-cs/tests/fixtures/ScriptTestAssembly";
const WEAVER_RELATIVE_PROJECT: &str = "dotnet/Acacia/Weaver/Acacia.Weaver.csproj";
const OUTPUT_RELATIVE_BIN: &str = "bin/ScriptTestAssembly/Release/net10.0";
const OUTPUT_RELATIVE_OBJ: &str = "obj/ScriptTestAssembly";

/// Paths produced by building `ScriptTestAssembly` with the pinned .NET SDK.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptTestAssemblyPaths {
    pub assembly_dll: PathBuf,
    pub runtime_config: PathBuf,
    pub engine_dll: PathBuf,
    pub output_dir: PathBuf,
}

/// Failures while building `ScriptTestAssembly` or extracting its Weaver metadata.
#[derive(Debug, thiserror::Error)]
pub enum ScriptTestAssemblyError {
    #[error(transparent)]
    Sdk(#[from] DotnetSdkError),
    #[error(transparent)]
    OutputLock(#[from] DotnetOutputError),
    #[error(transparent)]
    Paths(#[from] acacia_paths::AcaciaPathError),
    #[error("spawn {command} for ScriptTestAssembly: {source}")]
    Spawn {
        command: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("dotnet build of {} failed ({status})", project.display())]
    BuildNonZeroExit { project: PathBuf, status: ExitStatus },
    #[error("Weaver metadata extraction into {} failed ({status})", output_dir.display())]
    MetadataNonZeroExit { output_dir: PathBuf, status: ExitStatus },
    #[error("expected staged ScriptTestAssembly artifact missing at {}", path.display())]
    MissingOutput { path: PathBuf },
}

/// Expected output paths for `ScriptTestAssembly` under the engine output root
/// (`acacia_paths::engine_output_root`) of the workspace it builds in.
pub fn script_test_assembly_paths(engine_output_root: &Path) -> ScriptTestAssemblyPaths {
    let output_dir = WHOLE_ENGINE.output_root(engine_output_root).join(OUTPUT_RELATIVE_BIN);
    ScriptTestAssemblyPaths {
        assembly_dll: output_dir.join("ScriptTestAssembly.dll"),
        runtime_config: output_dir.join("ScriptTestAssembly.runtimeconfig.json"),
        engine_dll: output_dir.join("Acacia.Engine.dll"),
        output_dir,
    }
}

/// Build `ScriptTestAssembly` (with `-c Release -p:AcaciaEditor=true`) and record
/// the pinned `hostfxr` marker beside its runtime config, serialized by the
/// engine output root lock.
pub fn build_script_test_assembly(workspace_root: &Path) -> Result<ScriptTestAssemblyPaths, ScriptTestAssemblyError> {
    let engine_output_root = acacia_paths::engine_output_root(workspace_root)?;
    let output_root = WHOLE_ENGINE.output_root(&engine_output_root);
    let _lock = lock_engine_output_root(&output_root, None, &|| false)?;

    let project_dir = workspace_root.join(FIXTURE_RELATIVE_DIR);
    let dotnet = ensure_pinned_dotnet_sdk(&Default::default())?;
    let status = dotnet
        .command_in(&project_dir)
        .args(["build", "-c", "Release"])
        .args(WHOLE_ENGINE.msbuild_arguments(&output_root))
        .status()
        .map_err(|source| ScriptTestAssemblyError::Spawn {
            command: "dotnet build",
            source,
        })?;
    if !status.success() {
        return Err(ScriptTestAssemblyError::BuildNonZeroExit {
            project: project_dir,
            status,
        });
    }

    let paths = script_test_assembly_paths(&engine_output_root);
    for required in [&paths.assembly_dll, &paths.runtime_config, &paths.engine_dll] {
        if !required.is_file() {
            return Err(ScriptTestAssemblyError::MissingOutput {
                path: required.to_path_buf(),
            });
        }
    }
    dotnet.write_hostfxr_marker(&paths.runtime_config)?;
    Ok(paths)
}

/// Run `Acacia.Weaver --metadata` over the staged `ScriptTestAssembly` (and,
/// when `include_package` is true, its companion `ScriptPackageAssembly.dll`
/// plus `Acacia.Engine.dll`), returning the binary metadata directory.
pub fn emit_script_test_metadata(
    workspace_root: &Path,
    paths: &ScriptTestAssemblyPaths,
    output_name: &str,
    include_package: bool,
) -> Result<PathBuf, ScriptTestAssemblyError> {
    let output_root = WHOLE_ENGINE.output_root(&acacia_paths::engine_output_root(workspace_root)?);
    let _lock = lock_engine_output_root(&output_root, None, &|| false)?;

    let weaver = workspace_root.join(WEAVER_RELATIVE_PROJECT);
    let output = output_root.join(OUTPUT_RELATIVE_OBJ).join(output_name);
    let rust_output = output.join("rust");
    let bin_output = output.join("bin");

    let dotnet = ensure_pinned_dotnet_sdk(&Default::default())?;
    let mut command = dotnet.command_in(workspace_root);
    command
        .args(["run", "-c", "Release", "--project"])
        .arg(&weaver)
        .args(WHOLE_ENGINE.msbuild_arguments(&output_root))
        .args(["--", "--metadata", "--assembly"])
        .arg(&paths.assembly_dll);

    if include_package {
        let package_dll = paths.assembly_dll.with_file_name("ScriptPackageAssembly.dll");
        if package_dll.is_file() {
            command.arg("--assembly").arg(package_dll);
        }
        // A project's assembly list ends with the engine, whose packages declare tasks.
        command.arg("--assembly").arg(&paths.engine_dll);
    }

    let status = command
        .arg("--rust-output-dir")
        .arg(&rust_output)
        .arg("--binary-output-dir")
        .arg(&bin_output)
        .status()
        .map_err(|source| ScriptTestAssemblyError::Spawn {
            command: "dotnet run Acacia.Weaver",
            source,
        })?;
    if !status.success() {
        return Err(ScriptTestAssemblyError::MetadataNonZeroExit {
            output_dir: output,
            status,
        });
    }

    for required in [
        rust_output.join("script_fields.rs"),
        bin_output.join("field_map.bin"),
        bin_output.join("behavior_manifest.json"),
        bin_output.join("data_manifest.json"),
        bin_output.join("descriptor_manifest.json"),
        bin_output.join("behavior_task_manifest.json"),
    ] {
        if !required.is_file() {
            return Err(ScriptTestAssemblyError::MissingOutput { path: required });
        }
    }
    Ok(bin_output)
}

#[cfg(test)]
#[path = "tests/script_test_assembly/mod.rs"]
mod tests;
