use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_paths::ManagedToolSource;
use acacia_scripting_build::{EngineBuildSettings, msbuild_property_arg};

use super::context::TestBuildHost;
use super::dotnet_command::build_failure;
use super::dotnet_output::DotnetOutput;
use super::managed::step_compile_csharp;
use super::{BuildContext, BuildError};
use crate::platform::{BuildProfile, TargetPlatform};

/// Pre-built test assemblies passed to `Acacia.Sdk` via MSBuild properties when
/// compiling project tests (`AcaciaTestAssembly=true`).
pub(super) struct TestAssemblies {
    pub(super) testing_dll: PathBuf,
    pub(super) editor_dll: Option<PathBuf>,
}

/// Compile project test sources through the normal managed build and metadata
/// pipeline. Each execution worker consumes this editor-play scripts directory.
pub fn compile_managed_project_tests(
    project_dir: &Path,
    canceled: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    deadline: std::time::Instant,
) -> Result<PathBuf, BuildError> {
    let check = || {
        acacia_process_supervisor::check_cancellation("prepare managed project tests", Some(deadline), &|| {
            canceled.load(std::sync::atomic::Ordering::Acquire)
        })
    };
    check()?;
    let mut context = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )?;
    context.process_cancellation = Some(std::sync::Arc::clone(canceled));
    context.process_deadline = Some(deadline);
    context.use_test_host(TestBuildHost::App);
    super::validate_scripting_package_for_build(&context)?;
    super::step_resolve_packages(&mut context)?;
    check()?;
    let scripts = step_compile_csharp(&context)?.scripts_dir;
    check()?;
    Ok(scripts)
}

/// `Acacia.Testing.dll`, and `Acacia.Editor.dll` for App-host tests, for
/// `Acacia.Sdk` to reference directly, from the build's [`ManagedToolSource`]:
/// `ACACIA_ENGINE_DIR` and an install ship them prebuilt and nothing is
/// built; a checkout compiles them against `engine_dll`, with the `settings`
/// that compiled it. The prebuilt ones are for a native player, so a browser
/// build compiles its own whatever the source, as it does its engine.
pub(super) fn prepare_test_assemblies(
    context: &BuildContext,
    engine_dll: &Path,
    settings: &EngineBuildSettings<'_>,
) -> Result<TestAssemblies, BuildError> {
    let need_editor = context.test_host == Some(TestBuildHost::App);
    if let ManagedToolSource::EngineDir(dir) | ManagedToolSource::Install(dir) = &context.managed_tool_source
        && !settings.browser
    {
        let prebuilt = |name: &str| {
            let path = dir.join(name);
            if path.is_file() {
                Ok(path)
            } else {
                Err(crate::error::ManagedBuildError::TestAssemblyNotFound { path })
            }
        };
        return Ok(TestAssemblies {
            testing_dll: prebuilt("Acacia.Testing.dll")?,
            editor_dll: need_editor.then(|| prebuilt("Acacia.Editor.dll")).transpose()?,
        });
    }

    let testing_dll = build_test_api_assembly(context, engine_dll, settings, "Testing")?;
    let editor_dll = if need_editor {
        Some(build_test_api_assembly(context, engine_dll, settings, "Editor")?)
    } else {
        None
    };
    Ok(TestAssemblies {
        testing_dll,
        editor_dll,
    })
}

fn build_test_api_assembly(
    context: &BuildContext,
    engine_dll: &Path,
    settings: &EngineBuildSettings<'_>,
    name: &str,
) -> Result<PathBuf, BuildError> {
    let sdk_project = context
        .engine_source_root
        .join(format!("dotnet/Acacia/{name}/Acacia.{name}.csproj"));
    let sdk_output = context
        .paths
        .product_dir()
        .join(format!("{}-managed", name.to_ascii_lowercase()));
    std::fs::create_dir_all(&sdk_output)?;
    let dotnet = super::dotnet_sdk(context)?;
    let dotnet_output = DotnetOutput::acquire(context, settings)?;
    let output = context.run_command(
        dotnet
            .command_in(&context.engine_source_root)
            .arg("build")
            .arg(&sdk_project)
            .args(["-c", "Debug", "--no-incremental", "--nologo", "-v", "quiet"])
            .arg("-o")
            .arg(&sdk_output)
            .arg(msbuild_property_arg(
                "AcaciaTestingEngineDll",
                &engine_dll.to_string_lossy(),
            ))
            .args(dotnet_output.arguments()),
        &format!("build managed test API Acacia.{name}"),
    )?;
    drop(dotnet_output);
    if !output.status.success() {
        return Err(build_failure(&format!("Acacia.{name}"), &output));
    }
    let sdk_dll = sdk_output.join(format!("Acacia.{name}.dll"));
    if !sdk_dll.is_file() {
        return Err(crate::error::ManagedBuildError::MissingBuildOutput {
            label: "managed test API",
            path: sdk_dll,
        }
        .into());
    }
    Ok(sdk_dll)
}

#[cfg(test)]
#[path = "../tests/build/managed_testing.rs"]
mod tests;
