use acacia_benchmark_support::NODE_FILE_FORMAT as NODE_FORMAT;

use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_test::{FailureKind, TestEvent, TestLanguage, TestResult, TestStatus};
use acacia_test_runner::TestRunRequest;

use crate::support::project as project_support;

/// Exercises authoring, generated project linkage, IPC, and the real App schedule.
#[test]
#[ignore = "compiles a fresh project worker and runs native script conformance cases"]
fn authored_native_project_discovers_and_executes_in_the_production_worker() {
    let directory = project_support::QualificationDirectory::new("ACACIA_NATIVE_TEST_PROJECT", "native-conformance");
    let project = directory.project.as_path();
    write_project(project);
    let runner = project_support::runner();
    let cases = runner
        .discover(project, Default::default())
        .expect("build and discover authored cases");
    assert_eq!(cases.len(), 6, "{cases:#?}");
    assert!(cases.iter().all(|case| case.language == TestLanguage::Rust));
    assert!(
        !project.join("constructor-ran").exists(),
        "discovery constructed a test"
    );
    assert!(!project.join("gameplay-ran").exists(), "discovery ran gameplay");
    let worlds: Vec<_> = cases
        .iter()
        .filter(|case| case.name.starts_with("WorldCase["))
        .collect();
    assert_eq!(worlds.len(), 2);
    assert_ne!(worlds[0].id, worlds[1].id);
    assert_eq!(worlds[0].covers, ["node.destroy"]);
    assert!(worlds.iter().all(|case| !case.parameters.is_empty()));

    let mut request = TestRunRequest::new(project);
    request.tags = vec!["conformance".to_owned()];
    let artifacts = project.join(format!("artifacts-{}", uuid::Uuid::new_v4()));
    request.artifact_root = Some(artifacts.clone());
    let mut events = Vec::new();
    let report = runner
        .run(&request, |event| events.push(event))
        .expect("run authored cases");
    assert_eq!(report.results.len(), cases.len());
    assert!(project.join("constructor-ran").exists());
    assert!(project.join("gameplay-ran").exists());
    assert!(
        project.join("library-loaded").exists(),
        "the test host loads the plugin that has no scripts"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, TestEvent::Finished { .. }))
            .count(),
        6
    );

    for (name, ticks) in [("WorldCase[two fixed ticks]", 2), ("WorldCase[three fixed ticks]", 3)] {
        let result = result(&report.results, name);
        assert!(result.passed(), "{result:#?}");
        assert!(result.frames >= 2 && result.fixed_ticks >= ticks);
        assert_observation(result, "setup", true.into());
        assert_observation(result, "input", "ordered tap and text".into());
        assert_observation(result, "waited_fixed_ticks", ticks.into());
        assert_observation(result, "teardown", true.into());
        assert!(
            result
                .artifacts
                .iter()
                .any(|path| { fs::read_to_string(path).is_ok_and(|text| text == "real project callback completed") }),
            "missing text evidence: {result:#?}"
        );
    }
    let gameplay = result(&report.results, "GameplayFault");
    assert_eq!(gameplay.status, TestStatus::Failed, "{gameplay:#?}");
    let fault = gameplay
        .failures
        .iter()
        .find(|failure| failure.kind == FailureKind::Script)
        .expect("ordinary gameplay panic must fail the case");
    let actual = acacia_test::engine::failure_actual(fault).expect("dispatch context");
    assert_eq!(actual["script"], "native_conformance::GameplayPanic");
    assert_eq!(actual["callback"], "Update");
    assert!(actual["frame"].as_u64().is_some());
    assert!(actual["entity"]["index"].as_u64().is_some());
    assert_observation(gameplay, "teardown", true.into());

    let both = result(&report.results, "BodyAndTeardownFault");
    assert_eq!(both.status, TestStatus::Failed);
    assert!(
        both.failures
            .iter()
            .any(|failure| failure.kind == FailureKind::Assertion && failure.message == "primary failure")
    );
    assert!(
        both.failures
            .iter()
            .any(|failure| failure.kind == FailureKind::Teardown && failure.message == "cleanup failure")
    );
    for (name, kind) in [
        ("FrameTimeout", FailureKind::Timeout),
        ("SetupFault", FailureKind::Setup),
    ] {
        let result = result(&report.results, name);
        assert_eq!(result.status, TestStatus::Failed, "{result:#?}");
        assert!(
            result.failures.iter().any(|failure| failure.kind == kind),
            "{result:#?}"
        );
        assert_observation(result, "teardown", true.into());
    }
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(report.artifact_root.join("results.json")).unwrap()).unwrap();
    assert_eq!(saved["results"].as_array().unwrap().len(), 6);
}

fn result<'a>(results: &'a [TestResult], name: &str) -> &'a TestResult {
    results
        .iter()
        .find(|result| result.descriptor.name == name)
        .unwrap_or_else(|| panic!("missing {name}: {results:#?}"))
}

fn assert_observation(result: &TestResult, name: &str, expected: serde_json::Value) {
    let values: Vec<_> = result.observations.iter().filter(|item| item.name == name).collect();
    assert_eq!(values.len(), 1, "expected exactly one {name}: {result:#?}");
    assert_eq!(values[0].value, expected);
}

fn write_project(project: &Path) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    fs::create_dir_all(project.join("scripts/src")).unwrap();
    for marker in ["constructor-ran", "gameplay-ran", "library-loaded"] {
        let path = project.join(marker);
        if path.exists() {
            fs::remove_file(path).unwrap();
        }
    }
    fs::write(
        project.join("acacia.toml"),
        r#"[project]
name = "native-conformance"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-script-rs", "acacia-input"]
[native_plugins]
game = { path = "scripts", importers = false }
library = { path = "library", importers = false }
"#,
    )
    .unwrap();
    let mut manifest = String::from(
        "[package]\nname = \"native-conformance\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[features]\nacacia-tests = [\"acacia/test-harness\", \"dep:acacia-test\", \"dep:acacia-ecs\", \"dep:acacia-input\"]\n[dependencies]\n",
    );
    for name in ["acacia", "acacia-ecs", "acacia-input", "acacia-test"] {
        let path = serde_json::to_string(&root.join("crates").join(name)).unwrap();
        let options = match name {
            "acacia" => ", default-features = false, features = [\"std\", \"script\", \"acacia-input\"]",
            "acacia-test" => ", optional = true, features = [\"native\"]",
            _ => ", optional = true",
        };
        manifest.push_str(&format!("{name} = {{ path = {path}{options} }}\n"));
    }
    acacia_project::cargo_workspace::write_default(project, &["scripts", "library"]).unwrap();
    fs::write(project.join("scripts/Cargo.toml"), manifest).unwrap();
    fs::create_dir_all(project.join("library/src")).unwrap();
    fs::write(
        project.join("library/Cargo.toml"),
        format!(
            "[package]\nname = \"native-library\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
             [lib]\ncrate-type = [\"cdylib\"]\n\
             [dependencies]\nacacia = {{ path = {:?}, default-features = false, features = [\"std\"] }}\n",
            root.join("crates/acacia")
        ),
    )
    .unwrap();
    fs::write(
        project.join("library/src/lib.rs"),
        include_str!("native_project/library.rs.in"),
    )
    .unwrap();
    fs::write(
        project.join("scripts/src/lib.rs"),
        include_str!("native_project/gameplay.rs.in"),
    )
    .unwrap();
    fs::write(
        project.join("scripts/src/cases.rs"),
        include_str!("native_project/cases.rs.in"),
    )
    .unwrap();
    fs::write(project.join("world.acacia"), fixture("Gameplay", true)).unwrap();
    fs::write(project.join("panic.acacia"), fixture("GameplayPanic", false)).unwrap();
}

fn fixture(script: &str, victim: bool) -> String {
    let mut text = format!(
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "Conformance"
format_version = {NODE_FORMAT}
[[node]]
id = "10000000-0000-0000-0000-000000000002"
name = "gameplay"
dimension = "general"
[node.scripts."native_conformance::{script}"]
"#
    );
    if victim {
        text.push_str(
            r#"[[node]]
id = "10000000-0000-0000-0000-000000000003"
name = "victim"
dimension = "general"
"#,
        );
    }
    text
}
