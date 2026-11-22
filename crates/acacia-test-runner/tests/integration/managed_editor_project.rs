use std::{fs, path::Path};

use acacia_test::{FailureKind, TestHost, TestLanguage, TestStatus};
use acacia_test_runner::TestRunRequest;

use crate::support::managed_project;
use crate::support::project as project_support;
use acacia_test_runner::stage_fresh_import_worker;

#[test]
#[ignore = "builds a managed project and exercises typed Editor routes over its loaded assembly"]
fn authored_managed_editor_case_uses_a_copied_authoring_session_across_frames() {
    let temporary = project_support::QualificationDirectory::new(
        "ACACIA_MANAGED_EDITOR_TEST_PROJECT",
        "managed-test-project",
    );
    let project = &temporary.project;
    managed_project::create_project(project);
    for name in [
        "rejected-editor-copy.txt",
        "rejected-editor-cleanup.txt",
        "rejected-app-cleanup.txt",
    ] {
        let marker = project.join(name);
        if marker.exists() {
            fs::remove_file(marker).unwrap();
        }
    }
    let manifest = fs::read_to_string(project.join("acacia.toml")).unwrap();
    fs::write(
        project.join("acacia.toml"),
        manifest.replace("\"acacia-input\"", "\"acacia-input\", \"acacia-ui\""),
    )
    .unwrap();
    acacia_gpu_test_support::play_project_on_linked_gpu(project);
    fs::write(
        project.join("assets/scripts/csharp/Tests/ManagedCases.cs"),
        include_str!("managed_editor_project/ManagedEditorCases.cs"),
    )
    .unwrap();
    let fixture = project.join("tests/fixtures/editor-project");
    fs::create_dir_all(fixture.join("assets/worlds")).unwrap();
    acacia_project::cargo_workspace::write_default(&fixture, &[]).unwrap();
    fs::write(
        fixture.join("acacia.toml"),
        "[project]\nname = \"editor-fixture\"\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[build]\nstartup_world = \"assets/worlds/editor.acacia\"\n",
    )
    .unwrap();
    let world = fixture.join("assets/worlds/editor.acacia");
    let original = include_str!("managed_editor_project/editor.acacia");
    fs::write(&world, original).unwrap();

    eprintln!("Managed Editor qualification: {}", project.display());
    let runner = project_support::runner();
    let descriptors = runner
        .discover(project, Default::default())
        .expect("discover managed Editor case");
    assert_eq!(descriptors.len(), 3, "{descriptors:#?}");
    assert!(
        descriptors
            .iter()
            .all(|case| case.language == TestLanguage::Csharp)
    );
    assert_eq!(
        descriptors
            .iter()
            .filter(|case| case.options.host == TestHost::Editor)
            .count(),
        2
    );
    assert!(!project.join("fixture-ran.txt").exists());
    stage_fresh_import_worker(project);

    let mut request = TestRunRequest::new(project);
    request.ids.push(
        descriptors
            .iter()
            .find(|case| case.name == "EditsAndUndoesThroughTheAuthoringHost")
            .unwrap()
            .id
            .clone(),
    );
    request.host = Some(TestHost::Editor);
    let report = runner
        .run(&request, |_| {})
        .expect("run managed Editor case");
    assert_eq!(report.results.len(), 1, "{report:#?}");
    let result = &report.results[0];
    assert!(result.passed(), "{result:#?}");
    assert!(result.frames >= 2, "{result:#?}");
    assert!(
        result
            .observations
            .iter()
            .any(|item| { item.name == "editor_teardown_completed" && item.value == true })
    );
    let copied = result
        .observations
        .iter()
        .find(|item| item.name == "editor_project")
        .and_then(|item| item.value.as_str())
        .expect("the typed Editor API must expose the isolated project path");
    assert_ne!(Path::new(copied), fixture);
    assert!(
        !Path::new(copied).exists(),
        "authoring fixture copy survived teardown"
    );
    assert_eq!(fs::read_to_string(world).unwrap(), original);
    assert!(project.join("fixture-ran.txt").exists());
    assert!(!project.join("gameplay-ran.txt").exists());

    for (name, host, marker, expected_kind, expected_message) in [
        (
            "RejectsEditorInputDuringStartup",
            TestHost::Editor,
            "rejected-editor-cleanup.txt",
            FailureKind::Capability,
            "gameplay input and semantic UI actions cannot target an Editor authoring session",
        ),
        (
            "RejectsAppInputDuringStartup",
            TestHost::App,
            "rejected-app-cleanup.txt",
            FailureKind::Assertion,
            "gamepad button",
        ),
    ] {
        let mut request = TestRunRequest::new(project);
        request.host = Some(host);
        request.ids.push(
            descriptors
                .iter()
                .find(|case| case.name == name)
                .unwrap()
                .id
                .clone(),
        );
        let report = runner
            .run(&request, |_| {})
            .expect("report rejected managed startup");
        assert_eq!(report.results.len(), 1, "{report:#?}");
        let result = &report.results[0];
        assert_eq!(result.status, TestStatus::Failed, "{result:#?}");
        assert!(
            result
                .failures
                .iter()
                .any(|failure| failure.kind == expected_kind
                    && failure.message.contains(expected_message)),
            "{result:#?}"
        );
        assert_eq!(
            fs::read_to_string(project.join(marker)).unwrap(),
            "completed"
        );
    }
    let rejected_copy = fs::read_to_string(project.join("rejected-editor-copy.txt")).unwrap();
    assert!(
        !Path::new(&rejected_copy).exists(),
        "rejected authoring copy survived teardown"
    );
    assert_eq!(
        fs::read_to_string(fixture.join("assets/worlds/editor.acacia")).unwrap(),
        original
    );
}
