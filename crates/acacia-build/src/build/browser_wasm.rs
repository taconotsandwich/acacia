use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{
    managed_engine_package_defines, msbuild_property_arg, walk_files, workspace_root, BuildContext,
    CliError,
};

pub(super) fn clean_browser_wasm_publish_cache(
    project_root: &Path,
    csproj: &Path,
    configuration: &str,
) -> Result<(), CliError> {
    let project_root = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let Some(script_project_dir) = csproj.parent() else {
        return Ok(());
    };

    let local_bin = script_project_dir.join("bin").join(configuration);
    remove_browser_wasm_dirs_below(&local_bin)?;
    let cache_bin = project_root
        .join(".acacia-cache")
        .join("scripts")
        .join("bin")
        .join(configuration);
    remove_browser_wasm_dirs_below(&cache_bin)?;

    let local_obj = script_project_dir.join("obj").join(configuration);
    remove_browser_wasm_relink_outputs_below(&local_obj)?;
    let cache_obj = project_root
        .join(".acacia-cache")
        .join("scripts")
        .join("obj")
        .join(configuration);
    remove_browser_wasm_relink_outputs_below(&cache_obj)?;

    Ok(())
}

fn remove_browser_wasm_dirs_below(root: &Path) -> Result<(), CliError> {
    if !root.exists() {
        return Ok(());
    }

    for entry in std::fs::read_dir(root)? {
        let path = entry?.path();
        if !path.is_dir() {
            continue;
        }

        if path.file_name() == Some(OsStr::new("browser-wasm")) {
            std::fs::remove_dir_all(&path)?;
        } else {
            remove_browser_wasm_dirs_below(&path)?;
        }
    }

    Ok(())
}

fn remove_browser_wasm_relink_outputs_below(root: &Path) -> Result<(), CliError> {
    if !root.exists() {
        return Ok(());
    }

    for entry in std::fs::read_dir(root)? {
        let path = entry?.path();
        if !path.is_dir() {
            continue;
        }

        if path.file_name() == Some(OsStr::new("browser-wasm")) {
            let relink_output = path.join("wasm").join("for-publish");
            if relink_output.exists() {
                std::fs::remove_dir_all(relink_output)?;
            }
        } else {
            remove_browser_wasm_relink_outputs_below(&path)?;
        }
    }

    Ok(())
}

pub(super) fn stage_relinked_browser_native_assets(
    ctx: &BuildContext,
    output_dir: &Path,
    configuration: &str,
) -> Result<(), CliError> {
    let obj_root = ctx.cache_dir.join("scripts/obj");
    let mut wasm_candidates = Vec::new();
    if obj_root.exists() {
        for path in walk_files(&obj_root)? {
            if path.file_name() == Some(OsStr::new("dotnet.native.wasm"))
                && is_browser_publish_native_asset(&path, configuration)
            {
                wasm_candidates.push(path);
            }
        }
    }

    if wasm_candidates.len() != 1 {
        let found = wasm_candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join("\n  ");
        return Err(CliError::Other(format!(
            "browser-wasm publish did not produce exactly one relinked dotnet.native.wasm for {configuration}; found {}{}",
            wasm_candidates.len(),
            if found.is_empty() {
                String::new()
            } else {
                format!(":\n  {found}")
            }
        )));
    }

    let native_dir = wasm_candidates[0].parent().ok_or_else(|| {
        CliError::Other("relinked browser native asset has no parent".to_string())
    })?;
    for name in ["dotnet.native.wasm", "dotnet.native.js"] {
        let src = native_dir.join(name);
        if !src.exists() {
            return Err(CliError::Other(format!(
                "browser-wasm publish did not produce required relinked native asset {}",
                src.display()
            )));
        }
        std::fs::copy(&src, output_dir.join(name))?;
    }

    let symbols_src = native_dir.join("dotnet.native.js.symbols");
    let symbols_dst = output_dir.join("dotnet.native.js.symbols");
    if symbols_src.exists() {
        std::fs::copy(symbols_src, symbols_dst)?;
    } else if symbols_dst.exists() {
        std::fs::remove_file(symbols_dst)?;
    }

    Ok(())
}

fn is_browser_publish_native_asset(path: &Path, configuration: &str) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent.file_name() != Some(OsStr::new("for-publish")) {
        return false;
    }
    let Some(wasm_dir) = parent.parent() else {
        return false;
    };
    if wasm_dir.file_name() != Some(OsStr::new("wasm")) {
        return false;
    }
    path.components()
        .any(|component| component.as_os_str() == OsStr::new(configuration))
        && path
            .components()
            .any(|component| component.as_os_str() == OsStr::new("browser-wasm"))
}

pub(super) fn build_browser_engine_dll(
    ctx: &BuildContext,
    configuration: &str,
) -> Result<PathBuf, CliError> {
    let csproj = workspace_root().join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let output_dir = ctx.build_dir.join("engine-browser");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(&output_dir)
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaBrowser=true")
        .arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            &managed_engine_package_defines(ctx),
        ))
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke browser Acacia.Engine build: {err}"
            ))
        })?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "browser Acacia.Engine build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }

    let dll = output_dir.join("Acacia.Engine.dll");
    if !dll.exists() {
        return Err(CliError::Other(format!(
            "browser Acacia.Engine build did not produce {}",
            dll.display()
        )));
    }
    Ok(dll)
}
