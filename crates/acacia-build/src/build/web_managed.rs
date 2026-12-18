use std::path::{Path, PathBuf};

use acacia_scripting_build::{DotnetSdk, msbuild_property_arg};

use super::browser_wasm::{
    prepare_browser_wasm_publish_cache, stage_browser_wasm_release_runtime, stage_relinked_browser_native_assets,
};
use super::dotnet_command::build_failure;
use super::dotnet_output::{DotnetOutput, browser_engine_settings};
use super::managed::{ManagedSdkBuildProps, managed_build_defines};
use super::managed_metadata::reset_metadata_assembly_list;
use super::managed_source_generator::msbuild_absolute_path;
use super::managed_testing::prepare_test_assemblies;
use super::web_boot::{web_cache_token_for_files, write_dotnet_boot_config, write_web_managed_config};
use super::web_bridge::write_web_bridge_artifacts;
use super::{BuildContext, BuildError};
use crate::platform::BuildProfile;

pub(super) fn build_web_csharp_project(
    ctx: &BuildContext,
    dotnet: &DotnetSdk,
    csproj: &Path,
    output_dir: &Path,
    metadata_assembly_list: &Path,
) -> Result<(), BuildError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    let release_publish_dir = if ctx.profile == BuildProfile::Release {
        std::fs::create_dir_all(ctx.paths.cache_dir())?;
        Some(
            tempfile::Builder::new()
                .prefix("browser-wasm-release-publish-")
                .tempdir_in(ctx.paths.cache_dir())?,
        )
    } else {
        None
    };
    let publish_dir = release_publish_dir.as_ref().map_or(output_dir, |dir| dir.path());
    reset_metadata_assembly_list(metadata_assembly_list)?;

    let (bridge_c, bridge_js, host_js, browser_exports_cs) = write_web_bridge_artifacts(ctx)?;
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let browser_engine_dll = build_browser_engine_dll(ctx, configuration)?;
    let package_defines = managed_build_defines(Some(&ctx.runtime_packages), ctx.role);
    let test_assemblies = if ctx.test_host.is_some() {
        Some(prepare_test_assemblies(ctx, &browser_engine_dll, &package_defines)?)
    } else {
        None
    };
    let sdk_props = ManagedSdkBuildProps {
        engine_assembly: &browser_engine_dll,
        entry_project: csproj,
        package_defines: &package_defines,
        package_script_projects: &[],
        metadata_assembly_list,
        test_assemblies: test_assemblies.as_ref(),
    };
    let sdk_args = sdk_props.msbuild_arguments()?;
    let host_js_arg = msbuild_absolute_path(&host_js)?;
    let bridge_c_arg = msbuild_absolute_path(&bridge_c)?;
    let browser_exports_arg = msbuild_absolute_path(&browser_exports_cs)?;

    let cache_arg = prepare_browser_wasm_publish_cache(ctx, csproj, configuration)?;

    dotnet.ensure_wasm_tools(&ctx.dotnet_control())?;
    let dotnet_output = DotnetOutput::acquire(ctx, &browser_engine_settings(&package_defines))?;
    let output = ctx.run_command(
        dotnet
            .command_in(&ctx.project_dir)
            .arg("publish")
            .arg(csproj)
            .arg("-c")
            .arg(configuration)
            .arg("-r")
            .arg(super::managed::managed_dotnet_rid(ctx.target)?)
            .arg("-o")
            .arg(publish_dir)
            .arg("--nologo")
            .arg("-p:WasmAppHost=false")
            .arg("-p:OutputType=Exe")
            .arg("-p:AllowUnsafeBlocks=true")
            .arg("-p:StartupObject=Acacia.Engine.GeneratedRuntimeBootstrap")
            .arg("-p:InvariantGlobalization=true")
            .arg("-p:UsingMicrosoftNETSdkWebAssembly=true")
            .arg("-p:WasmBuildNative=true")
            .arg(cache_arg)
            .arg(format!("-p:WasmEnableThreads={}", ctx.uses_audio_worklet()))
            .arg(format!("-p:WasmMainJSPath={}", host_js_arg.display()))
            .args(&sdk_args)
            .args(dotnet_output.arguments())
            .arg(msbuild_property_arg(
                "AcaciaBrowserExportsFile",
                &browser_exports_arg.to_string_lossy(),
            ))
            .arg(msbuild_property_arg(
                "AcaciaWebBridgeC",
                &bridge_c_arg.to_string_lossy(),
            )),
        "publish browser-wasm scripts",
    )?;
    drop(dotnet_output);

    if !output.status.success() {
        return Err(crate::error::WebBuildError::BrowserWasmPublishNonZeroExit {
            status: output.status,
            stdout: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }
        .into());
    }

    let assembly_name = acacia_project::scaffold::csproj_assembly_name(csproj);
    stage_relinked_browser_native_assets(ctx, publish_dir, configuration)?;
    if ctx.profile == BuildProfile::Release {
        stage_browser_wasm_release_runtime(publish_dir, output_dir, &assembly_name)?;
    }
    let browser_runtime_token = web_cache_token_for_files(
        output_dir,
        &[
            "dotnet.native.wasm",
            "dotnet.native.js",
            "dotnet.native.worker.mjs",
            "dotnet.runtime.js",
            "dotnet.diagnostics.js",
        ],
    )?;
    write_dotnet_boot_config(output_dir, &assembly_name, Some(&browser_runtime_token))?;
    write_web_managed_config(output_dir, &assembly_name)?;
    std::fs::copy(&bridge_js, output_dir.join("acacia_web_bridge.js"))?;
    Ok(())
}

pub(super) fn build_browser_engine_dll(ctx: &BuildContext, configuration: &str) -> Result<PathBuf, BuildError> {
    let workspace = &ctx.engine_source_root;
    let csproj = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let output_dir = ctx.paths.engine_browser_dir();
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let dotnet = super::dotnet_sdk(ctx)?;
    let package_defines = managed_build_defines(Some(&ctx.runtime_packages), ctx.role);
    let dotnet_output = DotnetOutput::acquire(ctx, &browser_engine_settings(&package_defines))?;
    let output = ctx.run_command(
        dotnet
            .command_in(workspace)
            .arg("build")
            .arg(&csproj)
            .arg("-c")
            .arg(configuration)
            .arg("-o")
            .arg(&output_dir)
            .arg("--nologo")
            .arg("-v")
            .arg("quiet")
            .args(dotnet_output.arguments()),
        "build browser Acacia.Engine",
    )?;
    drop(dotnet_output);

    if !output.status.success() {
        return Err(build_failure("browser Acacia.Engine", &output));
    }

    let dll = output_dir.join("Acacia.Engine.dll");
    if !dll.exists() {
        return Err(crate::error::ManagedBuildError::MissingBuildOutput {
            label: "browser Acacia.Engine",
            path: dll,
        }
        .into());
    }
    Ok(dll)
}
