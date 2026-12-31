use acacia_benchmark_support::NODE_FILE_FORMAT as NODE_FORMAT;

use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_test::{FailureKind, TestHost, TestStatus};
use acacia_test_runner::{TestRunRequest, TestTarget};

use crate::support::project as project_support;
use acacia_test_runner::stage_import_worker;

#[test]
#[ignore = "builds a real desktop Player bundle and executes its packed startup world"]
fn native_cases_execute_in_the_packaged_player_with_packed_assets() {
    qualify_player(TestTarget::Native, None);
}

#[test]
#[ignore = "requires a mobile toolchain and an explicitly selected test device"]
fn native_cases_execute_on_mobile_player_with_packed_assets() {
    let target: TestTarget = std::env::var("ACACIA_MOBILE_TEST_TARGET")
        .expect("select android or ios-simulator with ACACIA_MOBILE_TEST_TARGET")
        .parse()
        .unwrap();
    assert!(matches!(target, TestTarget::Android | TestTarget::IosSimulator));
    let device =
        std::env::var("ACACIA_MOBILE_TEST_DEVICE").expect("select the owned device with ACACIA_MOBILE_TEST_DEVICE");
    qualify_player(target, Some(device));
}

fn qualify_player(target: TestTarget, device: Option<String>) {
    let directory = project_support::QualificationDirectory::new("ACACIA_PLAYER_TEST_PROJECT", "player-conformance");
    let project = &directory.project;
    write_project(project, target);
    let runner = project_support::runner();
    let cases = runner
        .discover(project, Default::default())
        .expect("discover native Player cases");
    assert_eq!(cases.len(), 3);
    assert!(cases.iter().all(|case| case.options.host == TestHost::Player));
    assert!(!project.join("test-constructed").exists());
    assert!(!project.join("gameplay-updated").exists());
    stage_import_worker();

    let mut request = TestRunRequest::new(project);
    request.target = target;
    request.device = device;
    let report = runner.run(&request, |_| {}).expect("run actual packaged Player");
    assert_eq!(report.results.len(), 3, "{report:#?}");
    let pass = report
        .results
        .iter()
        .find(|result| result.descriptor.name == "PackedWorld")
        .unwrap();
    assert!(pass.passed(), "{pass:#?}");
    assert!(pass.frames > 0 && pass.fixed_ticks >= 2);
    assert!(
        pass.observations
            .iter()
            .any(|item| item.name == "packed-name" && item.value == "packed startup")
    );
    assert!(
        pass.observations
            .iter()
            .any(|item| item.name == "teardown-live" && item.value == true)
    );
    let fault = report
        .results
        .iter()
        .find(|result| result.descriptor.name == "GameplayFault")
        .unwrap();
    assert_eq!(fault.status, TestStatus::Failed, "{fault:#?}");
    let failure = fault
        .failures
        .iter()
        .find(|failure| failure.kind == FailureKind::Script)
        .expect("packaged gameplay panic must fail the case");
    let actual = acacia_test::engine::failure_actual(failure).expect("dispatch context");
    assert_eq!(actual["script"], "player_conformance::Gameplay");
    assert_eq!(actual["callback"], "Update");
    assert!(actual["frame"].as_u64().is_some_and(|frame| frame > 0));
    assert!(actual["entity"]["index"].as_u64().is_some());
    assert!(
        fault
            .observations
            .iter()
            .any(|item| item.name == "teardown-live" && item.value == true)
    );
    let mismatch = report
        .results
        .iter()
        .find(|result| result.descriptor.name == "WrongFixture")
        .unwrap();
    assert_eq!(mismatch.status, TestStatus::Failed, "{mismatch:#?}");
    assert!(
        mismatch
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::Capability),
        "{mismatch:#?}"
    );
    if target == TestTarget::Native {
        assert!(project.join("test-constructed").exists());
        assert!(project.join("gameplay-updated").exists());
    }

    let target = match target {
        TestTarget::Native => acacia_build::TargetPlatform::detect_host(),
        TestTarget::Android => acacia_build::TargetPlatform::Android,
        TestTarget::IosSimulator => acacia_build::TargetPlatform::IosSimulator,
        TestTarget::Web => unreachable!(),
    };
    let built = project.join("builds/tests").join(target.package_token()).join("dev");
    assert!(built.join("data/runtime.bin").is_file());
    assert!(built.join("data/catalog.bin").is_file());
    let runs: Vec<_> = fs::read_dir(project.join("builds/runs")).unwrap().collect();
    assert!(
        runs.is_empty(),
        "the folder the Player started from outlived the run: {runs:?}"
    );
}

fn write_project(project: &Path, target: TestTarget) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    fs::create_dir_all(project.join("scripts/src")).unwrap();
    fs::create_dir_all(project.join("assets/worlds")).unwrap();
    for marker in ["test-constructed", "gameplay-updated"] {
        let path = project.join(marker);
        if path.exists() {
            fs::remove_file(path).unwrap();
        }
    }
    let mut packages = vec!["acacia-script-rs"];
    match target {
        TestTarget::Native => {}
        TestTarget::Android => packages.push("acacia-platform-android"),
        TestTarget::IosSimulator => packages.push("acacia-platform-ios-sim"),
        TestTarget::Web => unreachable!("native Player cases do not target Web"),
    }
    fs::write(
        project.join("player-conformance.acaprj"),
        format!(
            r#"[project]
[engine]
version = "0.1.0"
[engine.packages]
enabled = {}
[native_plugins]
game = {{ path = "scripts" }}
[build]
startup_world = "assets/worlds/startup.acacia"
"#,
            serde_json::to_string(&packages).unwrap()
        ),
    )
    .unwrap();
    let mut manifest = String::from(
        "[package]\nname = \"player-conformance\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[features]\nacacia-tests = [\"acacia/test-harness\", \"dep:acacia-test\", \"dep:acacia-ecs\"]\n[dependencies]\n",
    );
    for name in ["acacia", "acacia-ecs", "acacia-test"] {
        let path = serde_json::to_string(&root.join("crates").join(name)).unwrap();
        let options = match name {
            "acacia" => ", default-features = false, features = [\"std\", \"script\"]",
            "acacia-test" => ", optional = true, features = [\"native\"]",
            _ => ", optional = true",
        };
        manifest.push_str(&format!("{name} = {{ path = {path}{options} }}\n"));
    }
    acacia_project::cargo_workspace::write_default(project, &["scripts"]).unwrap();
    fs::write(project.join("scripts/Cargo.toml"), manifest).unwrap();
    fs::write(
        project.join("scripts/src/lib.rs"),
        include_str!("player_project/scripts.rs.in"),
    )
    .unwrap();
    fs::write(
        project.join("assets/worlds/startup.acacia"),
        format!(
            r#"[node_file]
id = "20000000-0000-0000-0000-000000000001"
name = "Packed startup"
format_version = {NODE_FORMAT}
[[node]]
id = "20000000-0000-0000-0000-000000000002"
name = "packed startup"
dimension = "general"
[node.scripts."player_conformance::Gameplay"]
"#
        ),
    )
    .unwrap();
}
