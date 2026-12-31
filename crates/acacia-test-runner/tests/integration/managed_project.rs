use std::{path::Path, process::Command, time::Instant};

use acacia_scripting_build::{DotnetSdk, DotnetSdkControl};
use acacia_test::TestHost;
use acacia_test_runner::{TestRunRequest, TestRuntime, TestTarget};

use crate::support::managed_project;
use crate::support::project as project_support;

#[test]
#[ignore = "builds a managed project and isolated native play worker; run explicitly for qualification"]
fn authored_managed_tests_use_the_live_project_and_stay_out_of_shipping_builds() {
    let temporary = project_support::QualificationDirectory::new("ACACIA_MANAGED_TEST_PROJECT", "managed-test-project");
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

/// Each case of the duel runs beside games of its own: a server of its plan,
/// or a server and clients the test starts. Two runs go at once, each in a
/// folder of its own, as two checkouts of one game do: their servers bind
/// ports of their own.
#[test]
#[ignore = "builds a managed server and desktop Player twice and runs each case beside games of its own"]
fn a_managed_client_joins_the_real_server_of_its_plan() {
    let directories = ["ACACIA_DUEL_TEST_PROJECT", "ACACIA_DUEL_TEST_PROJECT_BESIDE"]
        .map(|environment| project_support::QualificationDirectory::new(environment, "duel-test-project"));
    let reports = std::thread::scope(|scope| {
        let runs = directories.each_ref().map(|directory| {
            scope.spawn(|| {
                let project = directory.project.as_path();
                write_duel_project(project);
                eprintln!("Managed plan qualification: {}", project.display());
                let run = project_support::runner().run(&TestRunRequest::new(project), |_| {});
                run.expect("run the client cases beside their servers")
            })
        });
        runs.map(|run| run.join().expect("the run did not panic"))
    });
    for report in &reports {
        let names: Vec<_> = report.results.iter().map(|result| &*result.descriptor.name).collect();
        assert_eq!(names.len(), 3, "{names:?}");
        let mut spawned = 0;
        for result in &report.results {
            assert!(result.passed(), "{result:#?}");
            let lines = result.logs.iter().map(|line| line.message.clone());
            let welcomed: Vec<String> = lines.filter(|line| line.starts_with("[server] welcomed")).collect();
            if result.descriptor.name.contains(SPAWNING_CASE) {
                assert_spawned_a_server_and_its_clients(result, &welcomed);
                spawned += 1;
            } else {
                assert_eq!(welcomed, ["[server] welcomed client 1"], "{result:#?}");
            }
        }
        assert_eq!(spawned, 1, "the case that starts its own games ran: {names:?}");
    }
}

fn write_duel_project(project: &Path) {
    managed_project::write_files(
        project,
        &[
            ("Cargo.toml", include_str!("managed_project/Cargo.toml")),
            (
                "duel-test-project.acaprj",
                include_str!("managed_project/duel/duel-test-project.acaprj"),
            ),
            (
                "assets/worlds/duel.acacia",
                include_str!("managed_project/duel/duel.acacia"),
            ),
            (
                "assets/scripts/csharp/DuelTestProject.csproj",
                include_str!("managed_project/ManagedTestProject.csproj"),
            ),
            (
                "assets/scripts/csharp/DuelMessages.cs",
                include_str!("managed_project/duel/DuelMessages.cs"),
            ),
            (
                "assets/scripts/csharp/DuelServer.cs",
                include_str!("managed_project/duel/DuelServer.cs"),
            ),
            (
                "assets/scripts/csharp/DuelClient.cs",
                include_str!("managed_project/duel/DuelClient.cs"),
            ),
            (
                "assets/scripts/csharp/Tests/DuelCases.cs",
                include_str!("managed_project/duel/DuelCases.cs"),
            ),
        ],
    );
    managed_project::configure_dotnet_project(project);
}

/// The case of the duel that starts a server and its clients itself.
const SPAWNING_CASE: &str = "AServerWelcomesTheClientsTheTestStarts";

/// The server welcomed three clients, the second of them twice by name, and
/// each game left what it printed in a folder of its own.
fn assert_spawned_a_server_and_its_clients(result: &acacia_test::TestResult, welcomed: &[String]) {
    let expected = [1, 2, 3].map(|client| format!("[server] welcomed client {client}"));
    assert_eq!(welcomed, expected, "{result:#?}");
    for folder in ["server/1", "first/1", "second/1", "second/2"] {
        let end = Path::new("instances").join(folder).join("output.log");
        let kept = result.artifacts.iter().find(|path| Path::new(path).ends_with(&end));
        let kept = kept.unwrap_or_else(|| panic!("no {}: {:#?}", end.display(), result.artifacts));
        assert!(Path::new(kept).is_file(), "{kept}");
    }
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
        deadline: Some(Instant::now().checked_add(project_support::build_timeout()).unwrap()),
        cancellation: None,
    };
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&control).expect("resolve pinned dotnet SDK");
    let workspace = acacia_paths::engine_source_root();
    let sdk_source = acacia_scripting_build::ensure_acacia_sdk_source(
        &dotnet,
        Some(workspace.as_path()),
        acacia_project::scaffold::ACACIA_SDK_VERSION,
        &control,
    )
    .expect("stage Acacia.Sdk local source");
    let dotnet = dotnet
        .with_acacia_sdk_source(&sdk_source, acacia_project::scaffold::ACACIA_SDK_VERSION)
        .expect("configure Acacia.Sdk local source");
    let engine_dll = acacia_paths::editor_scripts_native_dir(project).join("Acacia.Engine.dll");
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
        .arg(acacia_scripting_build::msbuild_property_arg(
            "AcaciaEngineAssembly",
            &engine_dll.to_string_lossy(),
        ))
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

fn inspect_shipping_assembly(dotnet: &DotnetSdk, assembly: &Path, directory: &Path, deadline: Option<Instant>) {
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
    let output = acacia_process_supervisor::run_captured(command, label, deadline, &|| false, &[])
        .unwrap_or_else(|error| panic!("{label}: {error}"));
    assert!(
        output.status.success(),
        "{label} failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
