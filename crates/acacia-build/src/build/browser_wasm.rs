use std::ffi::OsStr;
use std::path::{MAIN_SEPARATOR, Path};

use acacia_fs::{WalkOptions, walk_files};
use acacia_scripting_build::msbuild_property_arg;

use super::{BuildContext, CliError, managed_msbuild::script_build_cache_dir};

const RELEASE_RUNTIME_FILES: [&str; 4] = [
    "dotnet.js",
    "dotnet.native.js",
    "dotnet.native.wasm",
    "dotnet.runtime.js",
];

pub(super) fn prepare_browser_wasm_publish_cache(
    ctx: &BuildContext,
    csproj: &Path,
    configuration: &str,
) -> Result<String, CliError> {
    let cache_dir = script_build_cache_dir(ctx);
    for directory in ["bin", "obj"] {
        if ctx.test_host.is_none()
            && let Some(script_project_dir) = csproj.parent()
        {
            remove_browser_wasm_dirs_for_configuration(&script_project_dir.join(directory), configuration)?;
        }
        remove_browser_wasm_dirs_for_configuration(&cache_dir.join(directory), configuration)?;
    }

    // Acacia.Sdk appends the scripts or project-tests subdirectory to this root.
    let cache_root = format!("{}{MAIN_SEPARATOR}", ctx.cache_dir.display());
    Ok(msbuild_property_arg("AcaciaCacheDir", &cache_root))
}

fn remove_browser_wasm_dirs_for_configuration(root: &Path, configuration: &str) -> Result<(), CliError> {
    if !root.exists() {
        return Ok(());
    }

    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_dir() {
            continue;
        }

        if path.file_name() == Some(OsStr::new(configuration)) {
            remove_browser_wasm_dirs_below(&path)?;
        } else {
            remove_browser_wasm_dirs_for_configuration(&path, configuration)?;
        }
    }

    Ok(())
}

fn remove_browser_wasm_dirs_below(root: &Path) -> Result<(), CliError> {
    if !root.exists() {
        return Ok(());
    }

    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_dir() {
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

pub(super) fn stage_relinked_browser_native_assets(
    ctx: &BuildContext,
    output_dir: &Path,
    configuration: &str,
) -> Result<(), CliError> {
    let obj_root = script_build_cache_dir(ctx).join("obj");
    let mut wasm_candidates = Vec::new();
    if obj_root.exists() {
        for path in walk_files(&obj_root, WalkOptions::default())? {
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

    let native_dir = wasm_candidates[0]
        .parent()
        .ok_or_else(|| CliError::Other("relinked browser native asset has no parent".to_string()))?;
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

    for name in ["dotnet.native.js.symbols", "dotnet.native.worker.mjs"] {
        let source = native_dir.join(name);
        let destination = output_dir.join(name);
        if source.is_file() {
            std::fs::copy(source, destination)?;
        } else if destination.exists() {
            std::fs::remove_file(destination)?;
        }
    }

    Ok(())
}

pub(super) fn stage_browser_wasm_release_runtime(
    publish_dir: &Path,
    output_dir: &Path,
    main_assembly_name: &str,
) -> Result<(), CliError> {
    for entry in std::fs::read_dir(publish_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name();
        let is_runtime_file = RELEASE_RUNTIME_FILES
            .iter()
            .any(|runtime_file| name == OsStr::new(runtime_file));
        if is_runtime_file
            || name == OsStr::new("dotnet.native.worker.mjs")
            || path.extension() == Some(OsStr::new("dll"))
        {
            std::fs::copy(&path, output_dir.join(name))?;
        }
    }

    let mut required = RELEASE_RUNTIME_FILES
        .iter()
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    required.push(format!("{main_assembly_name}.dll"));
    for name in required {
        if !output_dir.join(&name).is_file() {
            return Err(CliError::Other(format!(
                "browser-wasm Release publish did not produce required runtime asset {name}"
            )));
        }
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

#[cfg(test)]
#[path = "../tests/build/browser_wasm.rs"]
mod tests;
