use std::path::PathBuf;

use super::managed_coreclr::{build_coreclr_project, publish_coreclr_self_contained};
use super::managed_field_scanner::generate_field_map_for_nativeaot;
use super::managed_packages::{compile_package_scripts, ensure_web_has_no_package_script_exports};
use super::managed_source_generator::{
    ensure_source_generator_dll, inject_source_generator_targets,
};
use super::managed_weaver::ensure_weaver_dll;
use super::runtime_toolchain::nativeaot_toolchain_path_prepends;
use super::web_managed::build_web_csharp_project;
use super::{resolve_engine_paths, workspace_root, BuildContext, CliError};
use crate::platform::{BuildProfile, TargetPlatform};
use acacia_project::scaffold::{resolve_entry_csproj, EntryProjectError};

pub(super) fn managed_engine_package_defines(ctx: &BuildContext) -> String {
    acacia_engine_packages::managed_engine_package_defines(&ctx.engine_packages)
}

pub(super) fn step_compile_csharp(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    eprintln!("step 5/14: compiling C#...");

    let output_dir = if ctx.target == TargetPlatform::Web {
        ctx.build_dir.join("scripts-web")
    } else {
        ctx.build_dir.join("scripts-native")
    };

    let scripts_dir = ctx.asset_dir.join("scripts");
    // Resolve the single ENTRY game csproj. Multiple csprojs (entry + library
    // ProjectReferences) require `[scripting].entry_assembly` in acacia.toml; a
    // loud error is raised rather than a silent first-match. Canonicalize the
    // result so it matches `$(MSBuildProjectFullPath)` in the generated
    // Directory.Build.props AcaciaEntryAssembly condition.
    let csproj = match resolve_entry_csproj(
        &scripts_dir,
        ctx.manifest.scripting.entry_assembly.as_deref(),
    ) {
        Ok(path) => Some(path.canonicalize().unwrap_or(path)),
        Err(EntryProjectError::NoCsproj(_)) => None,
        Err(err) => return Err(CliError::Other(err.to_string())),
    };

    // Build the IL weaver before regenerating Directory.Build.props so
    // `resolve_engine_paths` (inside `refresh_project_directory_build_props`) finds
    // the built `Acacia.Weaver.dll` and wires the weave target into the props. Only
    // needed when there are scripts to weave.
    if csproj.is_some() {
        ensure_weaver_dll()?;
    }

    if ctx.target == TargetPlatform::Web {
        if let Some(csproj) = csproj {
            refresh_project_directory_build_props(&ctx, Some(&csproj))?;
            build_web_csharp_project(ctx, &csproj, &output_dir)?;
            eprintln!("  browser-wasm script build complete");
        } else {
            eprintln!("  no .csproj found in assets/scripts/, skipping");
            reset_empty_script_output(&output_dir)?;
        }
        ensure_web_has_no_package_script_exports(ctx)?;
        return Ok(output_dir);
    }

    let Some(csproj) = csproj else {
        eprintln!("  no .csproj found in assets/scripts/, skipping");
        reset_empty_script_output(&output_dir)?;
        return Ok(output_dir);
    };

    refresh_project_directory_build_props(&ctx, Some(&csproj))?;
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
        // the NativeAOT runtime loader hard-requires the field-map/behavior-
        // manifest pair, so this is required, not best-effort.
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

fn reset_empty_script_output(output_dir: &std::path::Path) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    Ok(())
}

fn refresh_project_directory_build_props(
    ctx: &BuildContext,
    entry_csproj: Option<&std::path::Path>,
) -> Result<(), CliError> {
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
        entry_csproj,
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
