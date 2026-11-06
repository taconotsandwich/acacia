use std::path::PathBuf;

use super::dotnet_command::{build_failure, build_project};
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
use super::{BuildContext, CliError, resolve_engine_paths, workspace_root};
use crate::platform::{
    BuildProfile, ManagedHostMode, TargetPlatform, resolve_managed_host_mode,
    resolve_requested_runtime,
};
use acacia_project::scaffold::{EntryProjectError, resolve_entry_csproj};

pub(super) struct ManagedBuildOutput {
    pub(super) scripts_dir: PathBuf,
    pub(super) host_mode: Option<ManagedHostMode>,
    pub(super) coreclr_entry_assembly: Option<String>,
}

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

pub(super) fn step_compile_csharp(ctx: &BuildContext) -> Result<ManagedBuildOutput, CliError> {
    let project_tests = ctx.test_host.is_some();
    let output_dir = if ctx.target == TargetPlatform::Web {
        ctx.build_dir.join("scripts-web")
    } else {
        ctx.build_dir.join("scripts-native")
    };

    let csproj = entry_csproj_for_build(ctx)?;
    let package_script_projects = if ctx.target == TargetPlatform::Web {
        ensure_web_has_no_package_script_exports(ctx)?;
        Vec::new()
    } else {
        resolve_package_script_projects(ctx)?
    };

    // Build the IL weaver and the Roslyn source generator before regenerating
    // Directory.Build.props so `resolve_engine_paths` (inside
    // `refresh_project_directory_build_props`) finds both built DLLs and wires the
    // weave target and the `<Analyzer>` reference into the props. Without the
    // generator, referenced library assemblies compile with no generated
    // registration code, so they carry no `Acacia.Engine` reference and the weaver
    // then fails to locate its marker type. Only needed when there are scripts to
    // build.
    if csproj.is_some() {
        ensure_weaver_dll(ctx)?;
        ensure_source_generator_dll(ctx)?;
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
                ctx,
                weaver_dll,
                &[metadata_assembly_list],
                &ctx.cache_dir.join("script-metadata/web-rust"),
                &output_dir,
            )?;
            eprintln!("  browser-wasm script build complete");
        } else {
            eprintln!("  no .csproj found in assets/scripts/csharp/, skipping");
            reset_empty_script_output(&output_dir)?;
        }
        return Ok(ManagedBuildOutput {
            scripts_dir: output_dir,
            host_mode: None,
            coreclr_entry_assembly: None,
        });
    }

    let Some(csproj) = csproj else {
        if !package_script_projects.is_empty() {
            return Err(CliError::Other(
                "package script exports require one entry C# project under assets/scripts/csharp so the runtime has a single managed bootstrap"
                    .to_string(),
            ));
        }
        eprintln!("  no .csproj found in assets/scripts/csharp/, skipping");
        reset_empty_script_output(&output_dir)?;
        return Ok(ManagedBuildOutput {
            scripts_dir: output_dir,
            host_mode: None,
            coreclr_entry_assembly: None,
        });
    };

    reset_empty_script_output(&output_dir)?;
    let package_defines = managed_engine_package_defines(ctx);
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let player_engine_dll = build_managed_engine_dll(
        ctx,
        configuration,
        &package_defines,
        ctx.test_host == Some(super::context::TestBuildHost::App),
    )?;
    let engine_paths = refresh_project_directory_build_props(
        ctx,
        Some(&csproj),
        &package_script_projects,
        Some(player_engine_dll),
    )?;
    let metadata_assembly_list = ctx.cache_dir.join("script-metadata/game-assemblies.txt");
    let build_props = if project_tests {
        super::managed_testing::prepare_test_build_props(
            ctx,
            &engine_paths.engine_dll,
            &package_defines,
        )?
    } else {
        ctx.project_dir.join("Directory.Build.props")
    };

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
                    ctx,
                    &csproj,
                    &output_dir,
                    "Debug",
                    &metadata_assembly_list,
                    Some(&build_props),
                    &package_defines,
                )?;
                eprintln!("  CoreCLR (framework-dependent) script build complete");
            }
            // Release ships a self-contained, ReadyToRun-precompiled CoreCLR
            // publish.
            BuildProfile::Release => {
                publish_coreclr_self_contained(
                    ctx,
                    &csproj,
                    &output_dir,
                    managed_dotnet_rid(ctx.target)?,
                    &metadata_assembly_list,
                    Some(&build_props),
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
        // host returns null. The generator DLL the targets file points at was
        // already built above.
        let injected_targets = inject_source_generator_targets(&csproj)?;
        reset_metadata_assembly_list(&metadata_assembly_list)?;
        let metadata_assembly_list_arg = msbuild_absolute_path(&metadata_assembly_list)?;
        let builder = acacia_scripting_build::NativeAotBuilder::new(&csproj)
            .control(ctx.dotnet_control())
            .output_dir(&output_dir)
            .configuration("Release")
            .runtime_identifier(managed_dotnet_rid(ctx.target)?)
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
                msbuild_absolute_path(&build_props)?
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
        ctx,
        require_weaver_dll(&engine_paths)?,
        &[metadata_assembly_list],
        &ctx.cache_dir.join("script-metadata/rust"),
        &output_dir,
    )?;

    Ok(ManagedBuildOutput {
        scripts_dir: output_dir,
        host_mode: Some(host_mode),
        coreclr_entry_assembly: (!use_aot)
            .then(|| acacia_project::scaffold::csproj_assembly_name(&csproj)),
    })
}

/// Resolve the single ENTRY game csproj. Multiple csprojs (entry + library
/// ProjectReferences) require `[scripting].entry_assembly` in acacia.toml; a
/// loud error is raised rather than a silent first-match. Canonicalize the
/// result so it matches `$(MSBuildProjectFullPath)` in the generated
/// Directory.Build.props AcaciaEntryAssembly condition.
///
/// With an entry csproj, the project's .NET SDK pin is brought to this
/// engine's before any `dotnet` runs in the project, as the editor's script
/// build does, so a project built only from the command line moves too.
fn entry_csproj_for_build(ctx: &BuildContext) -> Result<Option<PathBuf>, CliError> {
    let csproj = match resolve_entry_csproj(
        &ctx.asset_dir.join("scripts/csharp"),
        ctx.manifest.scripting.entry_assembly.as_deref(),
    ) {
        Ok(path) => path.canonicalize().unwrap_or(path),
        Err(EntryProjectError::NoCsproj(_)) => return Ok(None),
        Err(err) => return Err(CliError::Other(err.to_string())),
    };
    acacia_project::scaffold::write_dotnet_global_json(&ctx.project_dir)
        .map_err(|err| CliError::Other(err.to_string()))?;
    Ok(Some(csproj))
}

pub(super) fn managed_dotnet_rid(target: TargetPlatform) -> Result<&'static str, CliError> {
    target.dotnet_rid().ok_or_else(|| {
        crate::platform::PlatformError::ManagedScriptingUnsupported {
            target: target.package_token().to_string(),
        }
        .into()
    })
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
            ensure_engine_dll_for_scripts(ctx)?;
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
    acacia_project::scaffold::generate_directory_build_props(
        &props_project_dir,
        &paths,
        &ctx.engine_packages,
        entry_csproj,
        managed_project_references,
    )
    .map_err(|err| CliError::Other(err.to_string()))?;
    Ok(paths)
}

fn build_managed_engine_dll(
    ctx: &BuildContext,
    configuration: &str,
    package_defines: &str,
    editor: bool,
) -> Result<PathBuf, CliError> {
    let workspace = workspace_root();
    let project = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let output_dir = ctx.build_dir.join("engine-managed");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let dotnet = super::dotnet_sdk(ctx)?;
    let output = ctx.run_command(
        dotnet
            .command_in(&workspace)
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
            .arg(if editor {
                "-p:AcaciaEditor=true"
            } else {
                "-p:AcaciaEditor=false"
            })
            .arg(super::managed_msbuild::msbuild_property_arg(
                "AcaciaEnginePackageDefines",
                package_defines,
            )),
        "player Acacia.Engine build",
    )?;
    if !output.status.success() {
        return Err(build_failure("player Acacia.Engine", &output));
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

fn ensure_engine_dll_for_scripts(ctx: &BuildContext) -> Result<(), CliError> {
    let workspace = workspace_root();
    let csproj = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !csproj.exists() {
        return Ok(());
    }
    build_project(ctx, &csproj, "Debug", "Acacia.Engine", "Acacia.Engine")
}

#[cfg(test)]
#[path = "../tests/build/managed_sdk_pin.rs"]
mod tests;
