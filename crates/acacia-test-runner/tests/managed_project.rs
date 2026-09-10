#![cfg(feature = "build")]

use acacia_test::TestHost;
use acacia_test_runner::{TestRuntime, TestTarget};

#[path = "support/managed_project.rs"]
mod managed_project;

#[test]
#[ignore = "builds a managed project and isolated native play worker; run explicitly for qualification"]
fn authored_managed_tests_use_the_live_project() {
    let temporary = managed_project::QualificationDirectory::new("ACACIA_MANAGED_TEST_PROJECT");
    let project = &temporary.project;
    managed_project::create_project(project);
    eprintln!("Managed project qualification: {}", project.display());
    let runner = managed_project::runner();
    managed_project::discover(&runner, project);
    managed_project::run_cases(
        &runner,
        project,
        TestHost::App,
        TestRuntime::Default,
        TestTarget::Native,
    );
}
