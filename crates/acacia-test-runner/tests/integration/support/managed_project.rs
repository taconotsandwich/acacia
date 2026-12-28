use std::path::Path;

use acacia_test::{FailureKind, TestEvent, TestHost, TestLanguage, TestStatus};
use acacia_test_runner::{TestRunRequest, TestRunner, TestRuntime, TestTarget};

pub fn discover(runner: &TestRunner, project: &Path) {
    let descriptors = runner
        .discover(project, Default::default())
        .expect("discover compiled managed cases");
    assert_eq!(descriptors.len(), 2, "discovered cases: {descriptors:#?}");
    assert!(
        descriptors
            .iter()
            .all(|descriptor| descriptor.language == TestLanguage::Csharp)
    );
    assert!(
        !project.join("fixture-ran.txt").exists(),
        "discovery constructed a test fixture"
    );
    assert!(
        !project.join("gameplay-ran.txt").exists(),
        "discovery entered the gameplay fixture"
    );
}

pub fn run_cases(runner: &TestRunner, project: &Path, host: TestHost, runtime: TestRuntime, target: TestTarget) {
    let mut request = TestRunRequest::new(project);
    request.host = Some(host);
    request.runtime = runtime;
    request.target = target;
    request.update_baselines = true;
    let report = runner
        .run(&request, |event| {
            if let TestEvent::Finished { result } = event {
                eprintln!("{}: {:?} {:?}", result.descriptor.name, result.status, result.failures);
            }
        })
        .expect("execute authored managed cases");
    assert_eq!(report.results.len(), 2);
    let passing = report
        .results
        .iter()
        .find(|result| result.descriptor.name == "RunsAgainstGameplay")
        .unwrap();
    assert!(passing.passed(), "passing case: {passing:#?}");
    assert!(passing.frames >= 6, "real async hooks and body should advance frames");
    assert!(
        passing
            .observations
            .iter()
            .any(|item| item.name == "gameplay_updates" && item.value.as_u64().is_some_and(|value| value >= 3))
    );
    assert!(
        passing
            .observations
            .iter()
            .any(|item| item.name == "awake_calls" && item.value == 1)
    );
    assert!(
        passing
            .observations
            .iter()
            .any(|item| item.name == "gameplay_events" && item.value.as_u64().is_some_and(|count| count >= 2))
    );
    let errors: Vec<_> = passing.logs.iter().filter(|log| log.level == "error").collect();
    assert_eq!(errors.len(), 1, "what the C# case logged: {:#?}", passing.logs);
    assert_eq!(errors[0].message, "the managed case logged this error");
    assert!(errors[0].frame > 0, "{:?}", errors[0]);
    let recording_path = passing
        .artifacts
        .iter()
        .find(|path| path.ends_with("input.json"))
        .unwrap();
    let recording = acacia_test::InputRecording::from_json(&std::fs::read_to_string(recording_path).unwrap()).unwrap();
    assert_eq!(recording.duration_frames, 2);
    assert_eq!(recording.commands.len(), 2);
    assert_eq!(recording.frame_delta, 1.0 / 60.0);
    let mut compare = TestRunRequest::new(project);
    compare.host = Some(host);
    compare.runtime = runtime;
    compare.target = target;
    compare.ids.push(passing.descriptor.id.clone());
    let compared = runner
        .run(&compare, |_| {})
        .expect("compare authored selected-state snapshots");
    assert_eq!(compared.results.len(), 1);
    assert!(compared.results[0].passed(), "snapshot comparison: {compared:#?}");
    for name in ["node-map.actual.json", "node-typed.actual.json"] {
        let path = compared.results[0]
            .artifacts
            .iter()
            .find(|path| path.ends_with(name))
            .unwrap();
        let state: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(state, serde_json::json!({"Name": "Prepared", "Alive": true}));
    }
    let failing = report
        .results
        .iter()
        .find(|result| result.descriptor.name == "ReportsFailureAfterAwait")
        .unwrap();
    assert_eq!(failing.status, TestStatus::Failed, "{failing:#?}");
    assert_eq!(failing.failures.len(), 1, "{failing:#?}");
    assert_eq!(failing.failures[0].kind, FailureKind::Assertion);
    assert!(failing.failures[0].frame.is_some_and(|frame| frame > 0));
    assert!(failing.failures[0].fixed_tick.is_some_and(|tick| tick > 0));
    assert!(failing.failures[0].message.contains("after a real engine frame"));
    for result in &report.results {
        assert!(
            result
                .observations
                .iter()
                .any(|item| item.name == "teardown_completed" && item.value == true)
        );
        let artifact = result
            .artifacts
            .iter()
            .find(|path| path.ends_with("teardown.txt"))
            .unwrap_or_else(|| panic!("missing teardown artifact: {result:#?}"));
        assert_eq!(std::fs::read_to_string(artifact).unwrap(), "completed");
    }
}

pub fn create_project(project: &Path) {
    let files = [
        ("Cargo.toml", include_str!("../managed_project/Cargo.toml")),
        (
            "managed-test-project.acaprj",
            include_str!("../managed_project/managed-test-project.acaprj"),
        ),
        (
            "assets/worlds/counter.acacia",
            include_str!("../managed_project/counter.acacia"),
        ),
        (
            "assets/scripts/csharp/ManagedTestProject.csproj",
            include_str!("../managed_project/ManagedTestProject.csproj"),
        ),
        (
            "assets/scripts/csharp/GameplayCounter.cs",
            include_str!("../managed_project/GameplayCounter.cs"),
        ),
        (
            "assets/scripts/csharp/Tests/ManagedCases.cs",
            include_str!("../managed_project/ManagedCases.cs"),
        ),
    ];
    write_files(project, &files);
    let marker_directory = serde_json::to_string(&project.to_string_lossy()).unwrap();
    std::fs::write(project.join("assets/scripts/csharp/QualificationMarkers.cs"), format!(
        "internal static class QualificationMarkers {{ public static void Write(string name, string value) {{ if (!System.OperatingSystem.IsBrowser() && !System.OperatingSystem.IsAndroid() && !System.OperatingSystem.IsIOS()) System.IO.File.WriteAllText(System.IO.Path.Combine({marker_directory}, name), value); }} }}"
    )).unwrap();
    for name in ["fixture-ran.txt", "gameplay-ran.txt"] {
        let marker = project.join(name);
        if marker.is_file() {
            std::fs::remove_file(marker).unwrap();
        }
    }
    configure_dotnet_project(project);
}

/// Write each source to its path in the project.
pub fn write_files(project: &Path, files: &[(&str, &str)]) {
    for (relative, source) in files {
        let path = project.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
}

pub(crate) fn configure_dotnet_project(project: &Path) {
    acacia_project::scaffold::write_dotnet_global_json(project).expect("pin the fixture's .NET and Acacia SDKs");
    // Qualification projects live under target/, which the engine checkout's
    // Directory.Build.props excludes from its compile items.
    std::fs::write(project.join("Directory.Build.props"), "<Project />\n").expect("isolate fixture MSBuild props");
}
