#![cfg(feature = "build")]

use acacia_test::TestHost;
use acacia_test_runner::{TestRuntime, TestTarget};

#[path = "support/import_worker.rs"]
mod import_worker;
#[path = "support/managed_project.rs"]
mod managed_project;
#[path = "support/project.rs"]
mod project_support;

#[test]
#[ignore = "builds a real managed desktop Player and executes its packed startup world"]
fn managed_cases_execute_in_the_packaged_player_with_packed_assets() {
    qualify_player(
        TestRuntime::Coreclr,
        "ACACIA_MANAGED_PLAYER_TEST_PROJECT",
        "debug",
    );
}

#[test]
#[ignore = "publishes and executes a real NativeAOT managed Player bundle"]
fn managed_cases_execute_in_the_nativeaot_player_with_packed_assets() {
    qualify_player(
        TestRuntime::Nativeaot,
        "ACACIA_MANAGED_AOT_TEST_PROJECT",
        "release",
    );
}

fn qualify_player(runtime: TestRuntime, environment: &str, profile: &str) {
    let temporary = project_support::QualificationDirectory::new(environment, "ManagedTestProject");
    let project = &temporary.project;
    managed_project::create_project(project);
    eprintln!("Managed Player qualification: {}", project.display());
    let runner = project_support::runner();
    managed_project::discover(&runner, project);
    import_worker::stage_fresh_import_worker(project);
    managed_project::run_cases(
        &runner,
        project,
        TestHost::Player,
        runtime,
        TestTarget::Native,
    );

    let target = acacia_build::TargetPlatform::detect_host();
    let built = project
        .join("build/tests")
        .join(target.as_str())
        .join(profile);
    assert!(built.join("data/runtime.bin").is_file());
    assert!(built.join("data/catalog.bin").is_file());
    assert!(project.join("fixture-ran.txt").is_file());
    assert!(project.join("gameplay-ran.txt").is_file());
}
