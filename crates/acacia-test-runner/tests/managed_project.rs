#![cfg(feature = "build")]

use std::{path::Path, process::Command, time::Instant};

use acacia_scripting_build::{DotnetSdk, DotnetSdkControl};
use acacia_test::TestHost;
use acacia_test_runner::{TestRuntime, TestTarget};

#[path = "support/managed_project.rs"]
mod managed_project;
#[path = "support/project.rs"]
mod project_support;

#[test]
#[ignore = "builds a managed project and isolated native play worker; run explicitly for qualification"]
fn authored_managed_tests_use_the_live_project_and_stay_out_of_shipping_builds() {
    let temporary = project_support::QualificationDirectory::new(
        "ACACIA_MANAGED_TEST_PROJECT",
        "ManagedTestProject",
    );
    let project = &temporary.project;
    managed_project::create_project(project);
    eprintln!("Managed project qualification: {}", project.display());
    let runner = project_support::runner();
    managed_project::discover(&runner, project);
    managed_project::run_cases(
        &runner,
        project,
        TestHost::App,
        TestRuntime::Default,
        TestTarget::Native,
    );
    qualify_shipping_exclusion(project);
}

fn qualify_shipping_exclusion(project: &Path) {
    let nested_tests = tempfile::Builder::new()
        .prefix("shipping-guard-")
        .tempdir_in(project.join("assets/scripts/csharp/Tests"))
        .unwrap();
    std::fs::write(
        nested_tests.path().join("ShippingGuard.cs"),
        "#error Nested authored test sources must not enter an ordinary build\n",
    )
    .unwrap();
    let control = DotnetSdkControl {
        deadline: Some(
            Instant::now()
                .checked_add(project_support::build_timeout())
                .unwrap(),
        ),
        cancellation: None,
    };
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&control)
        .expect("resolve pinned dotnet SDK");
    let checks = project.join("caches/qualification-checks");
    let shipping = checks.join("normal-scripts");
    if shipping.exists() {
        std::fs::remove_dir_all(&shipping).unwrap();
    }
    let mut command = dotnet.command_in(project);
    command
        .args([
            "build",
            "assets/scripts/csharp/ManagedTestProject.csproj",
            "--disable-build-servers",
            "--no-incremental",
            "--nologo",
            "-v",
            "quiet",
            "-m:1",
            "-nodeReuse:false",
            "-p:UseSharedCompilation=false",
        ])
        .arg("-o")
        .arg(&shipping);
    run_dotnet(&mut command, "ordinary project build", control.deadline);
    assert!(
        !shipping.join("Acacia.Testing.dll").exists(),
        "ordinary build copied the testing SDK"
    );
    inspect_shipping_assembly(
        &dotnet,
        &shipping.join("ManagedTestProject.dll"),
        &checks.join("inspector"),
        control.deadline,
    );
}

fn inspect_shipping_assembly(
    dotnet: &DotnetSdk,
    assembly: &Path,
    directory: &Path,
    deadline: Option<Instant>,
) {
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(directory.join("Inspector.csproj"), r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings></PropertyGroup></Project>"#).unwrap();
    std::fs::write(
        directory.join("global.json"),
        acacia_scripting_build::pinned_global_json(),
    )
    .unwrap();
    std::fs::write(
        directory.join("Program.cs"),
        include_str!("managed_project/ShippingInspector.cs"),
    )
    .unwrap();
    let mut command = dotnet.command_in(directory);
    command
        .args([
            "run",
            "--project",
            "Inspector.csproj",
            "--disable-build-servers",
            "--verbosity",
            "quiet",
            "-p:UseSharedCompilation=false",
            "--",
        ])
        .arg(assembly);
    run_dotnet(&mut command, "ordinary assembly inspection", deadline);
}

fn run_dotnet(command: &mut Command, label: &str, deadline: Option<Instant>) {
    command
        .env("MSBUILDDISABLENODEREUSE", "1")
        .env("DOTNET_CLI_USE_MSBUILD_SERVER", "0");
    let output = acacia_process_supervisor::run_captured(command, label, deadline, &|| false)
        .unwrap_or_else(|error| panic!("{label}: {error}"));
    assert!(
        output.status.success(),
        "{label} failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
