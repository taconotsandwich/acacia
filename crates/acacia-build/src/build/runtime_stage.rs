use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_fs::{WalkOptions, copy_dir_recursive, walk_files};

use crate::platform::TargetPlatform;

use super::{
    BuildContext, CliError,
    content_image::write_content_image,
    managed_metadata::{BUILD_METADATA_ARTIFACTS, RUNTIME_METADATA_ARTIFACTS},
    no_std_host::NoStdHostShape,
    wasm, workspace_root,
};

// Stages (copies) the runtime binary, scripts, and data into
// build/<target>/<profile>/linked/. Despite the name this performs no linking:
// the runtime was already linked by the cargo build in step_compile_runtime.
pub(super) fn step_link(
    ctx: &BuildContext,
    runtime_dir: &Path,
    scripts_dir: &Path,
    coreclr_entry_assembly: Option<&str>,
) -> Result<PathBuf, CliError> {
    eprintln!("  target: {}", ctx.target.as_str());

    let output_dir = ctx.build_dir.join("linked");
    let product_name = ctx.product_name();
    replace_linked_dir(&output_dir, |staging_dir| {
        if ctx.host_kind().is_no_std() {
            match NoStdHostShape::for_target(ctx.target) {
                Some(NoStdHostShape::DesktopShell) => {
                    let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
                    let exe_path = staging_dir.join(&product_name);
                    std::fs::copy(runtime, &exe_path)?;
                    make_executable(&exe_path)?;
                    eprintln!(
                        "  staged executable: {}",
                        output_dir.join(&product_name).display()
                    );
                }
                Some(NoStdHostShape::BareStaticlib) => {
                    stage_bare_host(runtime_dir, staging_dir)?;
                    eprintln!("  staged bare host artifacts: {}", output_dir.display());
                }
                None => {
                    return Err(CliError::Other(format!(
                        "no no_std host staging exists for '{}'",
                        ctx.target.package_token()
                    )));
                }
            }

            let staged_data = staging_dir.join("data");
            copy_payload_dir(&ctx.build_dir.join("data"), &staged_data)?;
            let temporary_image = staging_dir.join("content.image");
            let summary = write_content_image(&staged_data, &temporary_image)?;
            std::fs::remove_dir_all(&staged_data)?;
            std::fs::create_dir_all(&staged_data)?;
            std::fs::rename(temporary_image, staged_data.join("content.image"))?;
            eprintln!(
                "  content image: {} entries, {} bytes",
                summary.entries, summary.bytes
            );
            return Ok(());
        }

        copy_payload_dir(&ctx.build_dir.join("data"), &staging_dir.join("data"))?;
        copy_payload_dir(scripts_dir, &staging_dir.join("scripts"))?;
        prune_non_runtime_script_artifacts(&staging_dir.join("scripts"), coreclr_entry_assembly)?;

        match ctx.target {
            TargetPlatform::Windows => {
                let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
                let exe_path = staging_dir.join(format!("{product_name}.exe"));
                std::fs::copy(runtime, &exe_path)?;
                eprintln!(
                    "  staged executable: {}",
                    output_dir.join(format!("{product_name}.exe")).display()
                );
            }
            TargetPlatform::Linux
            | TargetPlatform::SteamOS
            | TargetPlatform::Fedora
            | TargetPlatform::Ubuntu
            | TargetPlatform::MacOS => {
                let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
                let exe_path = staging_dir.join(&product_name);
                std::fs::copy(runtime, &exe_path)?;
                make_executable(&exe_path)?;
                eprintln!(
                    "  staged executable: {}",
                    output_dir.join(&product_name).display()
                );
            }
            TargetPlatform::Android => {
                let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
                let lib_path = staging_dir.join("libacacia_runtime.so");
                std::fs::copy(runtime, &lib_path)?;
                eprintln!(
                    "  staged Android native library: {}",
                    output_dir.join("libacacia_runtime.so").display()
                );
            }
            TargetPlatform::Ios | TargetPlatform::IosSimulator => {
                let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
                let lib_path = staging_dir.join("libacacia_runtime.a");
                std::fs::copy(runtime, &lib_path)?;
                eprintln!(
                    "  staged iOS static library: {}",
                    output_dir.join("libacacia_runtime.a").display()
                );
            }
            TargetPlatform::Web => {
                let runtime = find_runtime_wasm_artifact(runtime_dir)?;
                let pkg_dir = staging_dir.join("pkg");
                std::fs::create_dir_all(&pkg_dir)?;
                wasm::run_wasm_bindgen(ctx, &runtime, &pkg_dir)?;
                eprintln!(
                    "  generated web wasm-bindgen package: {}",
                    output_dir.join("pkg").display()
                );
            }
            TargetPlatform::Bare => return Err(CliError::BareHostPending),
        }
        Ok(())
    })?;
    Ok(output_dir)
}

fn stage_bare_host(runtime_dir: &Path, staging_dir: &Path) -> Result<(), CliError> {
    for artifact in ["libacacia_host.a", "acacia-runtime-linkcheck"] {
        let source = runtime_dir.join(artifact);
        if !source.is_file() {
            return Err(CliError::Other(format!(
                "bare host artifact not found at {}",
                source.display()
            )));
        }
        std::fs::copy(source, staging_dir.join(artifact))?;
    }
    make_executable(&staging_dir.join("acacia-runtime-linkcheck"))?;

    let header = workspace_root().join("crates/acacia-boot/include/acacia_host.h");
    if !header.is_file() {
        return Err(CliError::Other(format!(
            "bare host C header not found at {}",
            header.display()
        )));
    }
    std::fs::copy(header, staging_dir.join("acacia_host.h"))?;
    Ok(())
}

fn replace_linked_dir(
    destination: &Path,
    populate: impl FnOnce(&Path) -> Result<(), CliError>,
) -> Result<(), CliError> {
    static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(0);

    let parent = destination.parent().ok_or_else(|| {
        CliError::Other(format!(
            "linked output has no parent directory: {}",
            destination.display()
        ))
    })?;
    std::fs::create_dir_all(parent)?;
    let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
    let unique = format!("{}-{id}", std::process::id());
    let staging = parent.join(format!(".linked.staging-{unique}"));
    let backup = parent.join(format!(".linked.backup-{unique}"));

    std::fs::create_dir(&staging)?;
    if let Err(error) = populate(&staging) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }

    let had_previous = destination.exists();
    if had_previous && let Err(error) = std::fs::rename(destination, &backup) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error.into());
    }
    if let Err(error) = std::fs::rename(&staging, destination) {
        if had_previous && let Err(restore_error) = std::fs::rename(&backup, destination) {
            return Err(CliError::Other(format!(
                "failed to install linked output ({error}) and restore the previous output: {restore_error}"
            )));
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error.into());
    }
    if had_previous {
        std::fs::remove_dir_all(backup)?;
    }
    Ok(())
}

fn find_runtime_wasm_artifact(runtime_dir: &Path) -> Result<PathBuf, CliError> {
    let binary_name = "acacia_runtime.wasm";
    let direct = runtime_dir.join(binary_name);
    if direct.is_file() {
        return Ok(direct);
    }

    let files = walk_files(runtime_dir, WalkOptions::default())?;
    let mut candidates: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name == binary_name)
                .unwrap_or(false)
        })
        .collect();
    candidates.sort_by_key(|path| {
        let depth = path.components().count();
        (depth, path.clone())
    });
    candidates.into_iter().next().ok_or_else(|| {
        CliError::Other(format!(
            "wasm runtime artifact not found in {}",
            runtime_dir.display()
        ))
    })
}

pub(super) fn runtime_artifact_name(target: TargetPlatform) -> Result<&'static str, CliError> {
    Ok(match target {
        TargetPlatform::Windows => "acacia-runtime.exe",
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => "acacia-runtime",
        TargetPlatform::Android => "libacacia_runtime.so",
        TargetPlatform::Ios | TargetPlatform::IosSimulator => "libacacia_runtime.a",
        TargetPlatform::Web => "acacia_runtime.wasm",
        TargetPlatform::Bare => return Err(CliError::BareHostPending),
    })
}

fn find_runtime_artifact(target: TargetPlatform, runtime_dir: &Path) -> Result<PathBuf, CliError> {
    let binary_name = runtime_artifact_name(target)?;

    // Fast path: cargo places the top-level binary directly in the artifact
    // directory. Checking it avoids walking the whole target tree, which for a
    // host build is now the shared workspace `target/` (tens of thousands of
    // files under deps/ and incremental/).
    let direct = runtime_dir.join(binary_name);
    if direct.is_file() {
        return Ok(direct);
    }

    let files = walk_files(runtime_dir, WalkOptions::default())?;
    let mut candidates: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name == binary_name)
                .unwrap_or(false)
        })
        .collect();
    // Prefer top-level cargo target outputs over `deps/<hash>` copies.
    candidates.sort_by_key(|p| {
        let depth = p.components().count();
        (depth, p.clone())
    });
    candidates.into_iter().next().ok_or_else(|| {
        CliError::Other(format!(
            "runtime artifact for {} not found in {}",
            target.as_str(),
            runtime_dir.display()
        ))
    })
}

pub(super) fn copy_payload_dir(src: &Path, dst: &Path) -> Result<(), CliError> {
    if !src.exists() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)?;
    Ok(())
}

/// Keep the resolved CoreCLR entry configuration and runtime script payload.
/// Referenced assembly configurations and build-time analyzers are not runtime inputs.
pub(super) fn prune_non_runtime_script_artifacts(
    scripts_dir: &Path,
    coreclr_entry_assembly: Option<&str>,
) -> Result<(), CliError> {
    if !scripts_dir.exists() {
        return Ok(());
    }
    let runtime_metadata_present =
        RUNTIME_METADATA_ARTIFACTS.map(|artifact| scripts_dir.join(artifact).is_file());
    if runtime_metadata_present[0] != runtime_metadata_present[1] {
        return Err(CliError::Other(format!(
            "runtime script metadata must stage {} and {} together",
            RUNTIME_METADATA_ARTIFACTS[0], RUNTIME_METADATA_ARTIFACTS[1]
        )));
    }
    for artifact in BUILD_METADATA_ARTIFACTS {
        let path = scripts_dir.join(artifact);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
    }
    acacia_scripting_build::retain_coreclr_runtime_config(scripts_dir, coreclr_entry_assembly)?;
    for entry in std::fs::read_dir(scripts_dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };

        // Match the analyzer assembly stem with a trailing dot so we only
        // drop `Acacia.SourceGenerator.dll`/`.pdb`/`.runtimeconfig.json`/
        // `.runtimeconfig.dev.json`/`.deps.json` and never an unrelated
        // assembly that happens to share the prefix.
        let drop = name.starts_with("Acacia.SourceGenerator.");

        if drop {
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
    }
    Ok(())
}

fn make_executable(path: &Path) -> Result<(), CliError> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(CliError::Other(format!(
            "runtime executable is not a regular file: {}",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/build/runtime_stage.rs"]
mod tests;
