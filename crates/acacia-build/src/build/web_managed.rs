use std::path::{Path, PathBuf};

use super::browser_wasm::{
    clean_browser_wasm_publish_cache, stage_browser_wasm_release_runtime, stage_relinked_browser_native_assets,
};
use super::dotnet_command::build_failure;
use super::dotnet_output::{DotnetOutput, browser_engine_settings};
use super::managed::managed_engine_package_defines;
use super::managed_metadata::reset_metadata_assembly_list;
use super::managed_source_generator::{
    ensure_source_generator_dll, inject_source_generator_targets_with_extra_compile, msbuild_absolute_path,
};
use super::web_boot::{web_cache_token_for_files, write_dotnet_boot_config, write_web_managed_config};
use super::web_bridge::write_web_bridge_artifacts;
use super::{BuildContext, CliError, workspace_root};
use crate::platform::BuildProfile;
use acacia_scripting_build::msbuild_property_arg;

pub(super) fn build_web_csharp_project(
    ctx: &BuildContext,
    csproj: &Path,
    output_dir: &Path,
    metadata_assembly_list: &Path,
    directory_build_props: &Path,
) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    let release_publish_dir = if ctx.profile == BuildProfile::Release {
        std::fs::create_dir_all(&ctx.cache_dir)?;
        Some(
            tempfile::Builder::new()
                .prefix("browser-wasm-release-publish-")
                .tempdir_in(&ctx.cache_dir)?,
        )
    } else {
        None
    };
    let publish_dir = release_publish_dir.as_ref().map_or(output_dir, |dir| dir.path());
    reset_metadata_assembly_list(metadata_assembly_list)?;

    ensure_source_generator_dll(ctx)?;
    let (bridge_c, bridge_js, host_js, browser_exports_cs) = write_web_bridge_artifacts(ctx)?;
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let browser_engine_dll = build_browser_engine_dll(ctx, configuration)?;
    let injected_targets = inject_source_generator_targets_with_extra_compile(
        csproj,
        Some(&browser_exports_cs),
        Some(&browser_engine_dll),
    )?;
    let package_defines = managed_engine_package_defines(ctx);
    let test_props;
    let directory_build_props = if ctx.test_host.is_some() {
        test_props = super::managed_testing::prepare_test_build_props(ctx, &browser_engine_dll, &package_defines)?;
        test_props.as_path()
    } else {
        directory_build_props
    };
    let directory_build_props_arg = msbuild_absolute_path(directory_build_props)?;
    let metadata_assembly_list_arg = msbuild_absolute_path(metadata_assembly_list)?;
    let host_js_arg = msbuild_absolute_path(&host_js)?;
    let bridge_c_arg = msbuild_absolute_path(&bridge_c)?;

    clean_browser_wasm_publish_cache(ctx, csproj, configuration)?;

    let dotnet = super::dotnet_sdk(ctx)?;
    dotnet.ensure_wasm_tools(&ctx.dotnet_control())?;
    let dotnet_output = DotnetOutput::acquire(ctx, &browser_engine_settings(&package_defines))?;
    let publish_output = ctx.run_command(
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
            .arg(format!("-p:WasmEnableThreads={}", ctx.uses_audio_worklet()))
            .arg(format!("-p:WasmMainJSPath={}", host_js_arg.display()))
            .args(dotnet_output.arguments())
            .arg(msbuild_property_arg(
                "AcaciaMetadataAssemblyList",
                &metadata_assembly_list_arg.to_string_lossy(),
            ))
            .arg(msbuild_property_arg(
                "DirectoryBuildPropsPath",
                &directory_build_props_arg.to_string_lossy(),
            ))
            .arg(format!("-p:AcaciaWebBridgeC={}", bridge_c_arg.display())),
        "publish browser-wasm scripts",
    );
    drop(dotnet_output);

    let _ = injected_targets.cleanup();
    let output = publish_output?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet publish browser-wasm failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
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

pub(super) fn build_browser_engine_dll(ctx: &BuildContext, configuration: &str) -> Result<PathBuf, CliError> {
    let workspace = workspace_root();
    let csproj = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let output_dir = ctx.build_dir.join("engine-browser");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let dotnet = super::dotnet_sdk(ctx)?;
    let package_defines = managed_engine_package_defines(ctx);
    let dotnet_output = DotnetOutput::acquire(ctx, &browser_engine_settings(&package_defines))?;
    let output = ctx.run_command(
        dotnet
            .command_in(&workspace)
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
        return Err(CliError::Other(format!(
            "browser Acacia.Engine build did not produce {}",
            dll.display()
        )));
    }
    Ok(dll)
}
