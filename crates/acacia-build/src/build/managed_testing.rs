use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_paths::install::InstallLayout;
use acacia_scripting_build::{EngineBuildSettings, msbuild_property_arg};

use super::context::TestBuildHost;
use super::dotnet_command::build_failure;
use super::dotnet_output::{DotnetOutput, game_engine_settings};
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
    context.test_host = Some(TestBuildHost::App);
    context.build_dir = context.project_dir.join("builds/editor/debug");
    super::validate_scripting_package_for_build(&context)?;
    super::step_resolve_packages(&mut context)?;
    check()?;
    let scripts = step_compile_csharp(&context)?.scripts_dir;
    check()?;
    Ok(scripts)
}

/// Resolve or compile `Acacia.Testing.dll` (and `Acacia.Editor.dll` for App-host
/// tests) against `engine_dll` so `Acacia.Sdk` can reference them directly.
pub(super) fn prepare_test_assemblies(
    context: &BuildContext,
    engine_dll: &Path,
    package_defines: &str,
) -> Result<TestAssemblies, BuildError> {
    let need_editor = context.test_host == Some(TestBuildHost::App);
    if let Some(bundle) = InstallLayout::current().as_ref().and_then(InstallLayout::bundle) {
        let dir = bundle.dotnet_dir();
        let testing_dll = dir.join("Acacia.Testing.dll");
        if testing_dll.is_file() {
            let editor_dll = if need_editor {
                let candidate = dir.join("Acacia.Editor.dll");
                candidate.is_file().then_some(candidate)
            } else {
                None
            };
            if !need_editor || editor_dll.is_some() {
                return Ok(TestAssemblies {
                    testing_dll,
                    editor_dll,
                });
            }
        }
    }

    let testing_dll = build_test_api_assembly(context, engine_dll, package_defines, "Testing")?;
    let editor_dll = if need_editor {
        Some(build_test_api_assembly(context, engine_dll, package_defines, "Editor")?)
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
    package_defines: &str,
    name: &str,
) -> Result<PathBuf, BuildError> {
    let sdk_project = context
        .engine_source_root
        .join(format!("dotnet/Acacia/{name}/Acacia.{name}.csproj"));
    let sdk_output = context.build_dir.join(format!("{}-managed", name.to_ascii_lowercase()));
    std::fs::create_dir_all(&sdk_output)?;
    let dotnet = super::dotnet_sdk(context)?;
    let dotnet_output = DotnetOutput::acquire(
        context,
        &EngineBuildSettings {
            editor: context.test_host == Some(TestBuildHost::App),
            ..game_engine_settings(package_defines)
        },
    )?;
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
