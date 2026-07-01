use std::path::{Path, PathBuf};

use super::managed_field_scanner::{generate_field_map_for_nativeaot, run_field_scanner_required};
use super::managed_packages::{compile_package_scripts, ensure_web_has_no_package_script_exports};
use super::managed_source_generator::{
    ensure_source_generator_dll, inject_source_generator_targets,
};
use super::runtime_toolchain::nativeaot_toolchain_path_prepends;
use super::web_managed::build_web_csharp_project;
use super::{fs::find_csproj, resolve_engine_paths, workspace_root, BuildContext, CliError};
use crate::platform::{BuildProfile, TargetPlatform};

pub(super) fn managed_engine_package_defines(ctx: &BuildContext) -> String {
    acacia_engine_packages::managed_engine_package_defines(&ctx.engine_packages)
}

pub(super) fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}

pub(super) fn step_compile_csharp(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    eprintln!("step 11/14: compiling C#...");

    let output_dir = if ctx.target == TargetPlatform::Web {
        ctx.build_dir.join("scripts-web")
    } else {
        ctx.build_dir.join("scripts-native")
    };

    let scripts_dir = ctx.asset_dir.join("scripts");
    let csproj = find_csproj(&scripts_dir);

    if ctx.target == TargetPlatform::Web {
        if let Some(csproj) = csproj {
            refresh_project_directory_build_props(&ctx)?;
            build_web_csharp_project(ctx, &csproj, &output_dir)?;
            eprintln!("  browser-wasm script build complete");
        } else {
            eprintln!("  no .csproj found in assets/scripts/, skipping");
            std::fs::create_dir_all(&output_dir)?;
        }
        ensure_web_has_no_package_script_exports(ctx)?;
        return Ok(output_dir);
    }

    let Some(csproj) = csproj else {
        eprintln!("  no .csproj found in assets/scripts/, skipping");
        std::fs::create_dir_all(&output_dir)?;
        return Ok(output_dir);
    };

    refresh_project_directory_build_props(&ctx)?;
    let package_defines = managed_engine_package_defines(ctx);

    // The managed runtime hosting mode is chosen by the TARGET, not the profile.
    // Desktop (Windows/macOS/Linux) always hosts CoreCLR (JIT): a dev build is
    // framework-dependent for fast iteration, a release build is published
    // self-contained (the whole .NET runtime bundled, ReadyToRun-precompiled) so
    // players need nothing installed. Device targets that cannot JIT (Android has
    // no CoreCLR, iOS forbids JIT) always AOT-compile, regardless of profile.
    let use_aot = ctx.target.requires_nativeaot();
    let nativeaot_path_prepends = nativeaot_toolchain_path_prepends(ctx.target)?;

    if !use_aot {
        match ctx.profile {
            BuildProfile::Dev => {
                build_coreclr_project(
                    &csproj,
                    &output_dir,
                    "Debug",
                    &ctx.cache_dir.join("field-scanner/project"),
                    &package_defines,
                )?;
                eprintln!("  CoreCLR (framework-dependent) script build complete");
            }
            BuildProfile::Release => {
                publish_coreclr_self_contained(
                    &csproj,
                    &output_dir,
                    ctx.target.dotnet_rid(),
                    &ctx.cache_dir.join("field-scanner/project"),
                    &package_defines,
                )?;
                eprintln!("  CoreCLR (self-contained, ReadyToRun) script publish complete");
            }
        }
    } else {
        // Inject Directory.Build.targets so the user game csproj gets the
        // Acacia source generator (and thus GeneratedRuntimeBootstrap with the
        // FFI exports). Without this the user assembly has no [UnmanagedCallersOnly]
        // surface and `dlsym(library, "acacia_managed_init")` from the Rust
        // host returns null.
        ensure_source_generator_dll()?;
        let injected_targets = inject_source_generator_targets(&csproj)?;
        let builder = acacia_scripting_build::NativeAotBuilder::new(&csproj)
            .output_dir(&output_dir)
            .configuration("Release")
            .runtime_identifier(ctx.target.dotnet_rid())
            .msbuild_property("AcaciaEnginePackageDefines", package_defines.clone())
            .prepend_path(nativeaot_path_prepends.clone());
        let result = builder.build();
        injected_targets.cleanup()?;
        result?;
        // The NativeAOT publish emits only the native GameAssembly.dylib into
        // `output_dir`; there is no IL assembly there for Acacia.FieldScanner to
        // reflect over. Produce one with a lightweight CoreCLR build of the same
        // csproj (mirroring `build_coreclr_project`) and scan it so `field_map.bin`
        // lands in `output_dir` for step_link to stage. Unlike the browser path,
        // the NativeAOT runtime loader hard-requires field_map.bin, so this is
        // required, not best-effort.
        generate_field_map_for_nativeaot(
            &csproj,
            &output_dir,
            &ctx.cache_dir.join("field-scanner/il"),
            &ctx.cache_dir.join("field-scanner/project"),
            &package_defines,
        )?;
        eprintln!("  NativeAOT compilation complete");
    }

    compile_package_scripts(
        ctx,
        &output_dir,
        use_aot,
        &nativeaot_path_prepends,
        &package_defines,
    )?;

    Ok(output_dir)
}

fn refresh_project_directory_build_props(ctx: &BuildContext) -> Result<(), CliError> {
    let paths = match resolve_engine_paths() {
        Some(paths) => paths,
        None => {
            ensure_engine_dll_for_scripts()?;
            resolve_engine_paths().ok_or_else(|| {
                CliError::Other(
                    "Acacia.Engine.dll not found; build dotnet/Acacia/Engine or set ACACIA_ENGINE_DIR"
                        .to_string(),
                )
            })?
        }
    };
    let props_project_dir = ctx
        .project_dir
        .canonicalize()
        .unwrap_or_else(|_| ctx.project_dir.to_path_buf());
    let package_defines = managed_engine_package_defines(ctx);
    acacia_project::scaffold::generate_directory_build_props(
        &props_project_dir,
        &paths,
        &package_defines,
    )
    .map_err(|err| CliError::Other(err.to_string()))
}

fn ensure_engine_dll_for_scripts() -> Result<(), CliError> {
    let csproj = workspace_root().join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !csproj.exists() {
        return Ok(());
    }
    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke `dotnet build` for Acacia.Engine: {err}"
            ))
        })?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "Acacia.Engine build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }
    Ok(())
}

pub(super) fn build_coreclr_project(
    csproj: &Path,
    output_dir: &Path,
    configuration: &str,
    field_scan_output_dir: &Path,
    package_defines: &str,
) -> Result<(), CliError> {
    std::fs::create_dir_all(output_dir)?;

    // The script csproj only needs to reference Acacia.Engine -- we silently
    // attach the source generator here so the user's project doesn't have
    // to know about engine-internal analyzers. Without this the FieldScanner
    // step downstream fails with "Generated ECS field manifest not found".
    let injected_targets = inject_source_generator_targets(csproj)?;

    let mut command = std::process::Command::new("dotnet");
    command
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(output_dir)
        .arg("-p:GenerateRuntimeConfigurationFiles=true");
    if !package_defines.is_empty() {
        command.arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ));
    }
    let build_status = command.output();

    // Always tear down the injected targets file before propagating errors.
    let _ = injected_targets.cleanup();

    let output =
        build_status.map_err(|e| CliError::Other(format!("failed to run dotnet build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet build failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner_required(csproj, output_dir, field_scan_output_dir)
}

/// Publish the game's C# scripts as a self-contained CoreCLR (JIT) payload for a
/// desktop release build.
///
/// Unlike the framework-dependent dev build, this bundles the entire .NET
/// runtime — CoreCLR, `libhostfxr`, and the framework assemblies — next to the
/// game assembly, so a shipped game needs nothing installed on the player's
/// machine, and precompiles the framework with ReadyToRun (crossgen2) to cut
/// JIT startup cost. The runtime resolves this bundled `libhostfxr` because it
/// sits in the same directory as the game's `*.runtimeconfig.json`.
///
/// `GenerateRuntimeConfigurationFiles=true` is required: a class-library project
/// emits no `*.runtimeconfig.json` by default, but on a `--self-contained`
/// publish the generated config carries `includedFrameworks`, which tells the
/// bundled hostfxr to resolve CoreCLR from this directory rather than a shared
/// framework. The runtime loader keys managed hosting on that config's presence.
///
/// Like a CoreCLR build, the published `GameAssembly.dll` is still IL (ReadyToRun
/// adds precompiled native code alongside it, it does not strip the IL), so
/// `Acacia.FieldScanner` reflects over it directly here — no separate IL build is
/// needed (that dance is only required for NativeAOT, which emits no IL).
fn publish_coreclr_self_contained(
    csproj: &Path,
    output_dir: &Path,
    rid: &str,
    field_scan_output_dir: &Path,
    package_defines: &str,
) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;

    // Attach the Acacia source generator (GeneratedRuntimeBootstrap + the ECS
    // field manifest the FieldScanner needs), exactly as the dev CoreCLR build
    // does. Without it the user assembly has no managed hosting surface.
    let injected_targets = inject_source_generator_targets(csproj)?;

    let mut command = std::process::Command::new("dotnet");
    command
        .arg("publish")
        .arg(csproj)
        .arg("-c")
        .arg("Release")
        .arg("-r")
        .arg(rid)
        .arg("--self-contained")
        .arg("true")
        .arg("-p:PublishReadyToRun=true")
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg("-o")
        .arg(output_dir);
    if !package_defines.is_empty() {
        command.arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ));
    }
    let publish_status = command.output();

    // Always tear down the injected targets file before propagating errors so a
    // cleanup failure can't mask the actual publish error.
    let _ = injected_targets.cleanup();

    let output = publish_status
        .map_err(|e| CliError::Other(format!("failed to run dotnet publish: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet publish (self-contained CoreCLR) failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner_required(csproj, output_dir, field_scan_output_dir)
}
