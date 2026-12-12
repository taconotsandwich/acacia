use std::path::{Path, PathBuf};

use acacia_project::scaffold::{EntryProjectError, resolve_entry_csproj};
use acacia_scripting_build::{DotnetSdk, ensure_acacia_sdk_source, msbuild_property_arg};

use super::context::TestBuildHost;
use super::dotnet_command::build_failure;
use super::dotnet_output::{DotnetOutput, script_engine_settings};
use super::managed_coreclr::{build_coreclr_project, publish_coreclr_self_contained};
use super::managed_metadata::{emit_script_metadata, reset_metadata_assembly_list};
use super::managed_packages::{ensure_web_has_no_package_script_exports, resolve_package_script_projects};
use super::managed_source_generator::msbuild_absolute_path;
use super::managed_testing::{TestAssemblies, prepare_test_assemblies};
use super::managed_weaver::ensure_weaver_dll;
use super::runtime::runtime_engine_package_ids_for_build;
use super::runtime_toolchain::nativeaot_toolchain_path_prepends;
use super::web_managed::build_web_csharp_project;
use super::{BuildContext, CliError, resolve_engine_paths, workspace_root};
use crate::platform::{
    BuildProfile, ManagedHostMode, TargetPlatform, resolve_managed_host_mode, resolve_requested_runtime,
};

pub(super) struct ManagedBuildOutput {
    pub(super) scripts_dir: PathBuf,
    pub(super) host_mode: Option<ManagedHostMode>,
    pub(super) coreclr_entry_assembly: Option<String>,
}

/// MSBuild properties passed to every `Acacia.Sdk` script build (CoreCLR,
/// NativeAOT, Web, and project test builds).
pub(super) struct ManagedSdkBuildProps<'a> {
    pub(super) engine_assembly: &'a Path,
    pub(super) entry_project: &'a Path,
    pub(super) package_defines: &'a str,
    pub(super) package_script_projects: &'a [PathBuf],
    pub(super) metadata_assembly_list: &'a Path,
    pub(super) test_assemblies: Option<&'a TestAssemblies>,
}

impl ManagedSdkBuildProps<'_> {
    pub(super) fn property_pairs(&self) -> Result<Vec<(String, String)>, CliError> {
        let mut props = vec![
            (
                "AcaciaEngineAssembly".to_string(),
                msbuild_absolute_path(self.engine_assembly)?
                    .to_string_lossy()
                    .into_owned(),
            ),
            (
                "AcaciaEntryProject".to_string(),
                msbuild_absolute_path(self.entry_project)?
                    .to_string_lossy()
                    .into_owned(),
            ),
            (
                "AcaciaMetadataAssemblyList".to_string(),
                msbuild_absolute_path(self.metadata_assembly_list)?
                    .to_string_lossy()
                    .into_owned(),
            ),
        ];
        if !self.package_defines.is_empty() {
            props.push((
                "AcaciaEnginePackageDefines".to_string(),
                self.package_defines.to_string(),
            ));
        }
        if !self.package_script_projects.is_empty() {
            let joined = self
                .package_script_projects
                .iter()
                .map(|path| msbuild_absolute_path(path).map(|abs| abs.to_string_lossy().into_owned()))
                .collect::<Result<Vec<_>, _>>()?
                .join(";");
            props.push(("AcaciaPackageScriptProjects".to_string(), joined));
        }
        if let Some(tests) = self.test_assemblies {
            props.push(("AcaciaTestAssembly".to_string(), "true".to_string()));
            props.push((
                "AcaciaTestingAssembly".to_string(),
                msbuild_absolute_path(&tests.testing_dll)?
                    .to_string_lossy()
                    .into_owned(),
            ));
            if let Some(editor_dll) = &tests.editor_dll {
                props.push(("AcaciaEditor".to_string(), "true".to_string()));
                props.push((
                    "AcaciaEditorAssembly".to_string(),
                    msbuild_absolute_path(editor_dll)?.to_string_lossy().into_owned(),
                ));
            }
        }
        Ok(props)
    }

    pub(super) fn msbuild_arguments(&self) -> Result<Vec<String>, CliError> {
        Ok(self
            .property_pairs()?
            .into_iter()
            .map(|(name, value)| msbuild_property_arg(&name, &value))
            .collect())
    }
}

pub(super) fn managed_engine_package_defines(ctx: &BuildContext) -> String {
    let mut defines = managed_engine_package_defines_for_build(&ctx.engine_packages, ctx.is_server());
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
    let _span = tracing::info_span!(
        target: "acacia::build",
        "step_compile_csharp",
        target = ctx.target.as_str(),
    )
    .entered();
    let project_tests = ctx.test_host.is_some();
    let editor_test_build = ctx.test_host == Some(TestBuildHost::App);
    let output_dir = if ctx.target == TargetPlatform::Web {
        ctx.build_dir.join("scripts-web")
    } else if editor_test_build {
        acacia_paths::editor_scripts_native_dir(&ctx.project_dir)
    } else {
        ctx.build_dir.join(acacia_paths::SCRIPTS_NATIVE_SUBDIR)
    };

    let csproj = entry_csproj_for_build(ctx)?;
    let package_script_projects = if ctx.target == TargetPlatform::Web {
        ensure_web_has_no_package_script_exports(ctx)?;
        Vec::new()
    } else {
        resolve_package_script_projects(ctx)?
    };

    if ctx.target == TargetPlatform::Web {
        if let Some(csproj) = csproj {
            ensure_weaver_dll(ctx)?;
            let (sdk_dotnet, _sdk_source) = prepare_sdk_dotnet(ctx)?;
            let metadata_assembly_list = ctx.cache_dir.join("script-metadata/web-assemblies.txt");
            build_web_csharp_project(ctx, &sdk_dotnet, &csproj, &output_dir, &metadata_assembly_list)?;
            let weaver_dll = resolve_weaver_dll()?;
            emit_script_metadata(
                ctx,
                &weaver_dll,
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
    ensure_weaver_dll(ctx)?;
    let (sdk_dotnet, sdk_source) = prepare_sdk_dotnet(ctx)?;
    let package_defines = managed_engine_package_defines(ctx);
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let dotnet_output = DotnetOutput::acquire(ctx, &script_engine_settings(&package_defines, ctx.test_host))?;
    let player_engine_dll = build_managed_engine_dll(ctx, configuration, &dotnet_output)?;
    drop(dotnet_output);
    let (metadata_assembly_list, rust_output_dir) = if editor_test_build {
        (
            acacia_paths::editor_script_metadata_assembly_list(&ctx.project_dir),
            output_dir.clone(),
        )
    } else {
        (
            ctx.cache_dir.join("script-metadata/game-assemblies.txt"),
            ctx.cache_dir.join("script-metadata/rust"),
        )
    };
    let test_assemblies = if project_tests {
        Some(prepare_test_assemblies(ctx, &player_engine_dll, &package_defines)?)
    } else {
        None
    };
    let sdk_props = ManagedSdkBuildProps {
        engine_assembly: &player_engine_dll,
        entry_project: &csproj,
        package_defines: &package_defines,
        package_script_projects: &package_script_projects,
        metadata_assembly_list: &metadata_assembly_list,
        test_assemblies: test_assemblies.as_ref(),
    };

    // The managed runtime hosting mode is resolved from the TARGET, the PROFILE,
    // and the requested runtime. Desktop dev always hosts CoreCLR (JIT); desktop
    // release defaults to a self-contained, ReadyToRun-precompiled CoreCLR publish
    // and can opt into a NativeAOT shared library. Device targets that cannot JIT
    // (Android, iOS) always AOT-compile.
    let requested_runtime =
        resolve_requested_runtime(ctx.managed_mode_override, ctx.manifest.scripting.runtime.as_deref())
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
                build_coreclr_project(ctx, &sdk_dotnet, &csproj, &output_dir, "Debug", &sdk_props)?;
                eprintln!("  CoreCLR (framework-dependent) script build complete");
            }
            BuildProfile::Release => {
                publish_coreclr_self_contained(
                    ctx,
                    &sdk_dotnet,
                    &csproj,
                    &output_dir,
                    managed_dotnet_rid(ctx.target)?,
                    &sdk_props,
                )?;
                eprintln!("  CoreCLR (self-contained, ReadyToRun) script publish complete");
            }
        }
    } else {
        reset_metadata_assembly_list(&metadata_assembly_list)?;
        let mut builder = acacia_scripting_build::NativeAotBuilder::new(&csproj, &workspace_root(), &package_defines)
            .control(ctx.dotnet_control())
            .acacia_sdk_source(&sdk_source, acacia_engine_identity::ENGINE_VERSION)
            .output_dir(&output_dir)
            .configuration("Release")
            .runtime_identifier(managed_dotnet_rid(ctx.target)?)
            .msbuild_property("StripSymbols", "true")
            .prepend_path(nativeaot_path_prepends.clone());
        for (name, value) in sdk_props.property_pairs()? {
            builder = builder.msbuild_property(name, value);
        }
        builder.build()?;
        if !ctx.target.requires_nativeaot() {
            prune_desktop_aot_debug_artifacts(&output_dir)?;
        }
        eprintln!("  NativeAOT compilation complete");
    }

    let weaver_dll = resolve_weaver_dll()?;
    emit_script_metadata(
        ctx,
        &weaver_dll,
        &[metadata_assembly_list],
        &rust_output_dir,
        &output_dir,
    )?;

    Ok(ManagedBuildOutput {
        scripts_dir: output_dir,
        host_mode: Some(host_mode),
        coreclr_entry_assembly: (!use_aot).then(|| acacia_project::scaffold::csproj_assembly_name(&csproj)),
    })
}

pub(super) fn prepare_sdk_dotnet(ctx: &BuildContext) -> Result<(DotnetSdk, PathBuf), CliError> {
    let dotnet = super::dotnet_sdk(ctx)?;
    let workspace = workspace_root();
    let workspace_opt = workspace
        .join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj")
        .is_file()
        .then_some(workspace.as_path());
    let sdk_source = ensure_acacia_sdk_source(
        &dotnet,
        workspace_opt,
        acacia_engine_identity::ENGINE_VERSION,
        &ctx.dotnet_control(),
    )?;
    let sdk_dotnet = dotnet.with_acacia_sdk_source(&sdk_source, acacia_engine_identity::ENGINE_VERSION)?;
    Ok((sdk_dotnet, sdk_source))
}

/// Resolve the single ENTRY game csproj. Multiple csprojs (entry + library
/// ProjectReferences) require `[scripting].entry_assembly` in acacia.toml; a
/// loud error is raised rather than a silent first-match.
///
/// With an entry csproj, the project's .NET SDK and `Acacia.Sdk` pin is checked
/// before any `dotnet` runs in the project.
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

fn prune_desktop_aot_debug_artifacts(output_dir: &Path) -> Result<(), CliError> {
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

fn reset_empty_script_output(output_dir: &Path) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    Ok(())
}

pub(super) fn build_managed_engine_dll(
    ctx: &BuildContext,
    configuration: &str,
    dotnet_output: &DotnetOutput,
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
            .args(dotnet_output.arguments()),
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

fn resolve_weaver_dll() -> Result<PathBuf, CliError> {
    if let Some(paths) = resolve_engine_paths(None)
        && let Some(weaver) = paths.weaver_dll
    {
        return Ok(weaver);
    }
    let workspace = workspace_root();
    for config in ["Release", "Debug"] {
        let candidate = workspace
            .join("target/dotnet/bin/Acacia.Weaver")
            .join(config)
            .join("net10.0/Acacia.Weaver.dll");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(CliError::Other(
        "Acacia.Weaver.dll is required for shipped metadata extraction".to_string(),
    ))
}

#[cfg(test)]
#[path = "../tests/build/managed_sdk_pin.rs"]
mod tests;
