use std::path::PathBuf;

use super::managed_coreclr::{build_coreclr_project, publish_coreclr_self_contained};
use super::managed_metadata::{emit_script_metadata, reset_metadata_assembly_list};
use super::managed_packages::{
    ensure_web_has_no_package_script_exports, resolve_package_script_projects,
};
use super::managed_source_generator::{
    ensure_source_generator_dll, inject_source_generator_targets, msbuild_absolute_path,
};
use super::managed_weaver::ensure_weaver_dll;
use super::runtime::runtime_engine_package_ids_for_build;
use super::runtime_toolchain::nativeaot_toolchain_path_prepends;
use super::web_managed::build_web_csharp_project;
use super::{resolve_engine_paths, workspace_root, BuildContext, CliError};
use crate::platform::{
    resolve_managed_host_mode, resolve_requested_runtime, BuildProfile, ManagedHostMode,
    TargetPlatform,
};
use acacia_project::scaffold::{resolve_entry_csproj, EntryProjectError};

pub(super) fn managed_engine_package_defines(ctx: &BuildContext) -> String {
    let mut defines =
        managed_engine_package_defines_for_build(&ctx.engine_packages, ctx.is_server());
    if ctx.is_server() {
        defines.push_str(";ACACIA_SERVER");
    }
    defines
}

pub(super) fn managed_engine_package_defines_for_build(
    packages: &acacia_engine_packages::ResolvedEnginePackages,
    headless: bool,
) -> String {
    std::iter::once("ACACIA_ENGINE_PACKAGE_FILTERED".to_string())
        .chain(
            runtime_engine_package_ids_for_build(packages, headless)
                .into_iter()
                .map(acacia_engine_packages::managed_engine_package_define),
        )
        .collect::<Vec<_>>()
        .join(";")
}

pub(super) fn managed_tooling_package_defines(ctx: &BuildContext) -> String {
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
    let package_script_projects = if ctx.target == TargetPlatform::Web {
        ensure_web_has_no_package_script_exports(ctx)?;
        Vec::new()
    } else {
        resolve_package_script_projects(ctx)?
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
            let paths = refresh_project_directory_build_props(
                ctx,
                Some(&csproj),
                &package_script_projects,
                None,
            )?;
            let metadata_assembly_list = ctx.cache_dir.join("script-metadata/web-assemblies.txt");
            build_web_csharp_project(
                ctx,
                &csproj,
                &output_dir,
                &metadata_assembly_list,
                &ctx.project_dir.join("Directory.Build.props"),
            )?;
            let weaver_dll = require_weaver_dll(&paths)?;
            emit_script_metadata(
                weaver_dll,
                &[metadata_assembly_list],
                &ctx.cache_dir.join("script-metadata/web-rust"),
                &output_dir,
            )?;
            eprintln!("  browser-wasm script build complete");
        } else {
            eprintln!("  no .csproj found in assets/scripts/, skipping");
            reset_empty_script_output(&output_dir)?;
        }
        return Ok(output_dir);
    }

    let Some(csproj) = csproj else {
        if !package_script_projects.is_empty() {
            return Err(CliError::Other(
                "package script exports require one entry C# project under assets/scripts so the runtime has a single managed bootstrap"
                    .to_string(),
            ));
        }
        eprintln!("  no .csproj found in assets/scripts/, skipping");
        reset_empty_script_output(&output_dir)?;
        return Ok(output_dir);
    };

    reset_empty_script_output(&output_dir)?;
    let package_defines = managed_engine_package_defines(ctx);
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let player_engine_dll = build_player_engine_dll(ctx, configuration, &package_defines)?;
    let engine_paths = refresh_project_directory_build_props(
        ctx,
        Some(&csproj),
        &package_script_projects,
        Some(player_engine_dll),
    )?;
    let metadata_assembly_list = ctx.cache_dir.join("script-metadata/game-assemblies.txt");

    // The managed runtime hosting mode is resolved from the TARGET, the PROFILE,
    // and the requested runtime. The request itself is CLI `--managed-mode` (if
    // set) with precedence over the manifest `[scripting].runtime`; an unknown
    // manifest value is rejected here, naming the offender. Desktop dev always
    // hosts CoreCLR (JIT) for fast iteration; a desktop release build
    // defaults to a self-contained, ReadyToRun-precompiled CoreCLR publish but
    // can opt into a single NativeAOT shared library. Device targets that cannot
    // JIT (Android has no CoreCLR, iOS forbids JIT) always AOT-compile. Web
    // returned earlier and never reaches the resolver.
    let requested_runtime = resolve_requested_runtime(
        ctx.managed_mode_override,
        ctx.manifest.scripting.runtime.as_deref(),
    )
    .map_err(|err| CliError::Other(err.to_string()))?;
    let host_mode = resolve_managed_host_mode(
        ctx.target,
        ctx.profile,
        requested_runtime,
        TargetPlatform::detect_host(),
    )
    .map_err(|err| CliError::Other(err.to_string()))?;
    let use_aot = matches!(host_mode, ManagedHostMode::NativeAot);
    let nativeaot_path_prepends = nativeaot_toolchain_path_prepends(ctx.target)?;

    if !use_aot {
        match ctx.profile {
            BuildProfile::Dev => {
                build_coreclr_project(
                    &csproj,
                    &output_dir,
                    "Debug",
                    &metadata_assembly_list,
                    Some(&ctx.project_dir.join("Directory.Build.props")),
                    &package_defines,
                )?;
                eprintln!("  CoreCLR (framework-dependent) script build complete");
            }
            // Release ships a self-contained, ReadyToRun-precompiled CoreCLR
            // publish.
            BuildProfile::Release => {
                publish_coreclr_self_contained(
                    &csproj,
                    &output_dir,
                    ctx.target.dotnet_rid(),
                    &metadata_assembly_list,
                    Some(&ctx.project_dir.join("Directory.Build.props")),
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
        reset_metadata_assembly_list(&metadata_assembly_list)?;
        let metadata_assembly_list_arg = msbuild_absolute_path(&metadata_assembly_list)?;
        let builder = acacia_scripting_build::NativeAotBuilder::new(&csproj)
            .output_dir(&output_dir)
            .configuration("Release")
            .runtime_identifier(ctx.target.dotnet_rid())
            // Strip native debug symbols from the ILC output. Exported
            // (UnmanagedCallersOnly) symbols the runtime dlsyms are preserved;
            // only debug info is dropped. This is already the Release AOT default
            // on macOS/Linux, but is set explicitly so the payload stays stripped
            // regardless of SDK/profile defaults.
            .msbuild_property("StripSymbols", "true")
            .msbuild_property("AcaciaEnginePackageDefines", package_defines.clone())
            .msbuild_property(
                "AcaciaMetadataAssemblyList",
                metadata_assembly_list_arg.to_string_lossy().into_owned(),
            )
            .msbuild_property(
                "DirectoryBuildPropsPath",
                msbuild_absolute_path(&ctx.project_dir.join("Directory.Build.props"))?
                    .to_string_lossy()
                    .into_owned(),
            )
            .prepend_path(nativeaot_path_prepends.clone());
        let result = builder.build();
        injected_targets.cleanup()?;
        result?;
        // Desktop opt-in AOT only: `StripSymbols=true` strips the dylib but emits
        // a separate `.dSYM` debug bundle (macOS) alongside `.pdb`/`.xml` from the
        // engine reference. Those are debug/doc artifacts, not runtime inputs, and
        // dwarf the stripped dylib; drop them so the staged payload is just the
        // dylib + metadata. Device targets (Android `.so`, iOS static `.a`) keep
        // their existing, separately-verified bundling untouched.
        if !ctx.target.requires_nativeaot() {
            prune_desktop_aot_debug_artifacts(&output_dir)?;
        }
        eprintln!("  NativeAOT compilation complete");
    }

    emit_script_metadata(
        require_weaver_dll(&engine_paths)?,
        &[metadata_assembly_list],
        &ctx.cache_dir.join("script-metadata/rust"),
        &output_dir,
    )?;

    Ok(output_dir)
}

/// Drop native/managed debug and documentation byproducts from a desktop
/// NativeAOT publish output so only the stripped dylib and runtime metadata are
/// staged. Removes `*.dSYM` bundles, `*.pdb`, and `*.xml` at the top level of
/// `output_dir`. None are loaded at runtime; the `.dSYM` in particular is the
/// bulk of the payload once the dylib itself is stripped.
fn prune_desktop_aot_debug_artifacts(output_dir: &std::path::Path) -> Result<(), CliError> {
    for entry in std::fs::read_dir(output_dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.ends_with(".dSYM") {
            std::fs::remove_dir_all(&path)?;
        } else if name.ends_with(".pdb") || name.ends_with(".xml") {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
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
    managed_project_references: &[PathBuf],
    exact_engine_dll: Option<PathBuf>,
) -> Result<acacia_project::scaffold::EnginePaths, CliError> {
    let paths = match resolve_engine_paths(exact_engine_dll.clone()) {
        Some(paths) => paths,
        None => {
            ensure_engine_dll_for_scripts()?;
            resolve_engine_paths(exact_engine_dll).ok_or_else(|| {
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
    // Directory.Build.props is shared IDE/tooling state, not a build artifact.
    // Keep it on the project's ordinary package surface; server-only symbols
    // are supplied as command-line MSBuild properties to the isolated build.
    let package_defines = managed_tooling_package_defines(ctx);
    acacia_project::scaffold::generate_directory_build_props(
        &props_project_dir,
        &paths,
        &package_defines,
        entry_csproj,
        managed_project_references,
    )
    .map_err(|err| CliError::Other(err.to_string()))?;
    Ok(paths)
}

fn build_player_engine_dll(
    ctx: &BuildContext,
    configuration: &str,
    package_defines: &str,
) -> Result<PathBuf, CliError> {
    let project = workspace_root().join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let output_dir = ctx.build_dir.join("engine-managed");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&project)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(&output_dir)
        .arg("--no-incremental")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaEditor=false")
        .arg(super::managed_msbuild::msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ))
        .output()
        .map_err(|error| {
            CliError::Other(format!(
                "failed to invoke player Acacia.Engine build: {error}"
            ))
        })?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "player Acacia.Engine build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )));
    }

    let dll = output_dir.join("Acacia.Engine.dll");
    if !dll.is_file() {
        return Err(CliError::Other(format!(
            "player Acacia.Engine build did not produce {}",
            dll.display()
        )));
    }
    Ok(dll)
}

fn require_weaver_dll(
    paths: &acacia_project::scaffold::EnginePaths,
) -> Result<&std::path::Path, CliError> {
    paths.weaver_dll.as_deref().ok_or_else(|| {
        CliError::Other("Acacia.Weaver.dll is required for shipped metadata extraction".to_string())
    })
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
