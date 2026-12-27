use std::path::{Path, PathBuf};
use std::time::SystemTime;

use acacia_engine_packages::managed_build_defines;
use acacia_scripting_build::{DotnetSdk, msbuild_property_arg};

use super::browser_publish::BrowserPublishReceipt;
use super::browser_wasm::{
    browser_wasm_cache_argument, prepare_browser_wasm_publish_cache, stage_browser_wasm_release_runtime,
    stage_relinked_browser_native_assets,
};
use super::dotnet_command::build_failure;
use super::dotnet_output::{DotnetOutput, browser_engine_settings};
use super::managed::ManagedSdkBuildProps;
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
    sdk_package: &Path,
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

    let bridge = write_web_bridge_artifacts(ctx)?;
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let browser_engine_dll = build_browser_engine_dll(ctx, configuration)?;
    let package_defines = managed_build_defines(Some(&ctx.runtime_packages), ctx.role.is_server());
    let engine_settings = browser_engine_settings(&package_defines);
    let test_assemblies = if ctx.test_host.is_some() {
        Some(prepare_test_assemblies(ctx, &browser_engine_dll, &engine_settings)?)
    } else {
        None
    };
    let sdk_props = ManagedSdkBuildProps {
        engine_assembly: &browser_engine_dll,
        entry_project: csproj,
        package_defines: &package_defines,
        package_script_projects: &[],
        metadata_assembly_list,
        editor_assembly: test_assemblies.as_ref().and_then(|tests| tests.editor_dll.as_deref()),
        test_assemblies: test_assemblies.as_ref(),
    };
    let sdk_args = sdk_props.msbuild_arguments()?;
    let host_js_arg = msbuild_absolute_path(&bridge.host_js_path)?;
    let bridge_object_arg = msbuild_absolute_path(&bridge.object_path)?;
    let bridge_js_library_arg = msbuild_absolute_path(&bridge.js_library_path)?;
    let browser_exports_arg = msbuild_absolute_path(&bridge.browser_exports_cs_path)?;
    let bridge_exports = bridge.emcc_exports.join("|");

    let dotnet = &dotnet.ensure_wasm_tools(&ctx.dotnet_control())?;
    let dotnet_output = DotnetOutput::acquire(ctx, &engine_settings)?;
    let mut arguments = [
        "-c",
        configuration,
        "-r",
        super::managed::managed_dotnet_rid(ctx.target)?,
        "--nologo",
        "-p:WasmAppHost=false",
        "-p:OutputType=Exe",
        "-p:AllowUnsafeBlocks=true",
        "-p:StartupObject=Acacia.Engine.GeneratedRuntimeBootstrap",
        "-p:InvariantGlobalization=true",
        "-p:UsingMicrosoftNETSdkWebAssembly=true",
        "-p:WasmBuildNative=true",
    ]
    .map(str::to_owned)
    .to_vec();
    arguments.push(browser_wasm_cache_argument(ctx));
    arguments.push(format!("-p:WasmEnableThreads={}", ctx.uses_audio_worklet()));
    arguments.push(format!("-p:WasmMainJSPath={}", host_js_arg.display()));
    arguments.extend(sdk_args);
    arguments.extend_from_slice(dotnet_output.arguments());
    arguments.push(msbuild_property_arg(
        "AcaciaBrowserExportsFile",
        &browser_exports_arg.to_string_lossy(),
    ));
    arguments.push(msbuild_property_arg(
        "AcaciaWebBridgeObject",
        &bridge_object_arg.to_string_lossy(),
    ));
    arguments.push(msbuild_property_arg(
        "AcaciaWebBridgeJsLibrary",
        &bridge_js_library_arg.to_string_lossy(),
    ));
    arguments.push(msbuild_property_arg("AcaciaWebBridgeExports", &bridge_exports));

    let mut inputs = vec![
        sdk_package,
        browser_engine_dll.as_path(),
        &bridge.object_path,
        &bridge.js_library_path,
        &bridge.host_js_path,
        &bridge.browser_exports_cs_path,
    ];
    inputs.extend(test_assemblies.iter().map(|tests| tests.testing_dll.as_path()));
    let receipt = BrowserPublishReceipt::capture(ctx, dotnet.version(), &arguments, &inputs)?;
    prepare_browser_wasm_publish_cache(ctx, configuration, &receipt)?;
    let started = SystemTime::now();
    let output = ctx.run_command(
        dotnet
            .command_in(&ctx.project_dir)
            .arg("publish")
            .arg(csproj)
            .arg("-o")
            .arg(publish_dir)
            .args(&arguments),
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
    stage_relinked_browser_native_assets(ctx, csproj, publish_dir, configuration)?;
    receipt.record(ctx, started)?;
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
    std::fs::copy(&bridge.js_path, output_dir.join("acacia_web_bridge.js"))?;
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
    let package_defines = managed_build_defines(Some(&ctx.runtime_packages), ctx.role.is_server());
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
