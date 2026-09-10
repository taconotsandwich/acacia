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
#[ignore = "publishes a browser-wasm managed project and executes it in a fresh headless browser"]
fn managed_cases_execute_in_the_browser_player_with_packed_assets() {
    let temporary = project_support::QualificationDirectory::new(
        "ACACIA_MANAGED_WEB_TEST_PROJECT",
        "ManagedTestProject",
    );
    let project = &temporary.project;
    managed_project::create_project(project);
    let manifest_path = project.join("acacia.toml");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap();
    std::fs::write(
        &manifest_path,
        manifest.replace(
            "enabled = [\"acacia-script-cs\", \"acacia-input\"]",
            "enabled = [\"acacia-script-cs\", \"acacia-input\", \"acacia-window\", \"acacia-platform-web\"]",
        ),
    )
    .unwrap();
    eprintln!("Managed browser qualification: {}", project.display());
    let runner = project_support::runner();
    managed_project::discover(&runner, project);
    import_worker::stage_fresh_import_worker(project);
    managed_project::run_cases(
        &runner,
        project,
        TestHost::Player,
        TestRuntime::Default,
        TestTarget::Web,
    );
}
