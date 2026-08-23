#[path = "breadth/registry.rs"]
mod breadth_registry;

pub(crate) const BUILD_IMPORT_WORKER_FIXTURE: &str = "import.build-libtest-worker";

pub(crate) fn breadth_steps() -> Vec<Step> {
    validate_breadth_registry()
        .expect("Cargo workspace metadata could not be read to generate breadth steps");
    let mut steps = vec![build_import_worker_fixture_step()];
    steps.extend(
        breadth_registry::steps()
            .expect("validated generated breadth steps must remain cached"),
    );
    steps
}

// The staged destination is whatever directory Cargo puts the acacia-build
// library test host in, so no artifact declaration can cover it and no cache
// entry can prove it still exists.
fn build_import_worker_fixture_step() -> Step {
    Step::command(
        BUILD_IMPORT_WORKER_FIXTURE,
        "acacia-build sibling import worker fixture",
        "cargo",
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--",
            "build-import-fixture",
            IMPORT_FIXTURE_WORKER,
        ],
    )
    .with_artifact_evidence()
    .requiring_host(HostPlatform::MacOsAarch64)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    .no_cache()
    .with_timeout(Duration::from_secs(1_200))
}

pub(crate) fn validate_breadth_registry() -> Result<(), String> {
    breadth_registry::validate()
}
