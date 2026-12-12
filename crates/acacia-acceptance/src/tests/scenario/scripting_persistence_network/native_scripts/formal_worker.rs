use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use crate::scenario::reviewed_native_scripts::lifecycle_worker;

#[test]
#[ignore = "scenario-owned subprocess worker"]
fn reviewed_native_lifecycle_worker() {
    crate::initialize_editor_registry();
    lifecycle_worker::run_lifecycle_worker()
        .unwrap_or_else(|error| panic!("reviewed native lifecycle worker failed: {error}"));
}

#[test]
fn runtime_play_install_initializes_editor_registry_for_worker_tests() {
    let scenario_root = tempfile::tempdir().expect("tempdir");
    let project_root = scenario_root.path().join("project");
    std::fs::create_dir_all(&project_root).unwrap();
    std::fs::write(
        project_root.join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-script-rs\"]\n",
    )
    .unwrap();
    let timestep = crate::FixedTimestep::parse("1/60").unwrap();
    let mut adapter = crate::RuntimePlayAdapter::install(
        crate::ClockControl::Fixed(timestep),
        crate::RandomnessControl::None,
        &project_root,
        scenario_root.path(),
    )
    .unwrap();
    let authored = acacia_node::parse_node_file(&format!(
        r#"
[node_file]
id = "11000000-0000-0000-0000-000000000000"
name = "worker-registry-test"
format_version = {NODE_FORMAT}

[[node]]
id = "11000000-0000-0000-0000-000000000001"
name = "Root"
dimension = "3d"
"#
    ))
    .unwrap();
    adapter
        .enter(&authored)
        .expect("RuntimePlayAdapter::enter must succeed with initialized editor registry");
}
