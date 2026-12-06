use std::path::{Path, PathBuf};

use super::context::TestBuildHost;
use super::dotnet_command::build_failure;
use super::dotnet_output::{DotnetOutput, game_engine_settings};
use super::managed::step_compile_csharp;
use super::{BuildContext, CliError, workspace_root};
use crate::platform::{BuildProfile, TargetPlatform};
use acacia_scripting_build::{EngineBuildSettings, msbuild_property_arg};

/// Compile project test sources through the normal managed build and metadata
/// pipeline. Each execution worker consumes this editor-play scripts directory.
pub fn compile_managed_project_tests(
    project_dir: &Path,
    canceled: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    deadline: std::time::Instant,
) -> Result<PathBuf, CliError> {
    let check = || {
        acacia_process_supervisor::check_cancellation("prepare managed project tests", Some(deadline), &|| {
            canceled.load(std::sync::atomic::Ordering::Acquire)
        })
    };
    check()?;
    let mut context = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::detect_host())?;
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

pub(super) fn prepare_test_build_props(
    context: &BuildContext,
    engine_dll: &Path,
    package_defines: &str,
) -> Result<PathBuf, CliError> {
    let sdk_dll = build_test_api_assembly(context, engine_dll, package_defines, "Testing")?;
    let editor_dll = if context.test_host == Some(TestBuildHost::App) {
        Some(build_test_api_assembly(context, engine_dll, package_defines, "Editor")?)
    } else {
        None
    };
    let directory = super::managed_msbuild::script_build_cache_dir(context);
    std::fs::create_dir_all(&directory)?;
    let props = directory.join("Directory.Build.props");
    std::fs::write(
        &props,
        test_build_props(
            &context.project_dir.join("Directory.Build.props"),
            &sdk_dll,
            editor_dll.as_deref(),
            &directory,
        ),
    )?;
    Ok(props)
}

fn build_test_api_assembly(
    context: &BuildContext,
    engine_dll: &Path,
    package_defines: &str,
    name: &str,
) -> Result<PathBuf, CliError> {
    let workspace = workspace_root();
    let sdk_project = workspace.join(format!("dotnet/Acacia/{name}/Acacia.{name}.csproj"));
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
            .command_in(&workspace)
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
        return Err(CliError::Other(format!(
            "managed test API build did not produce {}",
            sdk_dll.display()
        )));
    }
    Ok(sdk_dll)
}

fn test_build_props(base: &Path, sdk: &Path, editor: Option<&Path>, output_root: &Path) -> String {
    let base = xml_escape(&base.to_string_lossy());
    let sdk = xml_escape(&sdk.to_string_lossy());
    let editor = editor
        .map(|path| {
            format!(
                "<Reference Include=\"Acacia.Editor\"><HintPath>{}</HintPath><Private>true</Private></Reference>",
                xml_escape(&path.to_string_lossy())
            )
        })
        .unwrap_or_default();
    let output_root = xml_escape(&output_root.to_string_lossy());
    format!(
        r#"<Project>
  <PropertyGroup>
    <AcaciaTestAssembly>true</AcaciaTestAssembly>
  </PropertyGroup>
  <Import Project="{base}" />
  <PropertyGroup>
    <AcaciaTestEntryAssembly Condition="'$(AcaciaEntryAssembly)' == 'true'">true</AcaciaTestEntryAssembly>
    <BaseOutputPath>{output_root}/bin/$(MSBuildProjectName)/</BaseOutputPath>
    <BaseIntermediateOutputPath>{output_root}/obj/$(MSBuildProjectName)/</BaseIntermediateOutputPath>
  </PropertyGroup>
  <ItemGroup>
    <CompilerVisibleProperty Include="AcaciaTestAssembly" />
    <CompilerVisibleProperty Include="AcaciaTestEntryAssembly" />
    <Reference Include="Acacia.Testing">
      <HintPath>{sdk}</HintPath>
      <Private>true</Private>
    </Reference>
    {editor}
  </ItemGroup>
</Project>
"#
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
#[path = "../tests/build/managed_testing.rs"]
mod tests;
