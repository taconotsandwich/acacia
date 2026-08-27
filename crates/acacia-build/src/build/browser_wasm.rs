use std::ffi::OsStr;
use std::path::Path;

use acacia_fs::{walk_files, WalkOptions};

use super::{BuildContext, CliError};

const RELEASE_RUNTIME_FILES: [&str; 4] = [
    "dotnet.js",
    "dotnet.native.js",
    "dotnet.native.wasm",
    "dotnet.runtime.js",
];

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

    remove_browser_wasm_dirs_for_configuration(&script_project_dir.join("bin"), configuration)?;
    remove_browser_wasm_dirs_for_configuration(
        &project_root.join(".acacia-cache/scripts/bin"),
        configuration,
    )?;
    remove_browser_wasm_dirs_for_configuration(&script_project_dir.join("obj"), configuration)?;
    remove_browser_wasm_dirs_for_configuration(
        &project_root.join(".acacia-cache/scripts/obj"),
        configuration,
    )?;

    Ok(())
}

fn remove_browser_wasm_dirs_for_configuration(
    root: &Path,
    configuration: &str,
) -> Result<(), CliError> {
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
    let obj_root = ctx.cache_dir.join("scripts/obj");
    let mut wasm_candidates = Vec::new();
    if obj_root.exists() {
        for path in walk_files(&obj_root, WalkOptions::default().unsorted())? {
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
        if is_runtime_file || path.extension() == Some(OsStr::new("dll")) {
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
