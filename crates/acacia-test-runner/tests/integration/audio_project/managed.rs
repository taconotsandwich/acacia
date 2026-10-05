use std::{fs, path::Path};

use acacia_test::{TestHost, TestLanguage};
use acacia_test_runner::{TestRunRequest, TestRuntime};

use crate::support::import_worker;

#[test]
#[ignore = "compiles C# and runs both audio APIs in the production script host"]
fn managed_offline_audio_matches_native_signals_clocks_recordings_and_cleanup() {
    qualify(
        TestHost::App,
        TestRuntime::Default,
        "ACACIA_AUDIO_MANAGED_TEST_PROJECT",
    );
}

#[test]
#[ignore = "builds and executes the packed CoreCLR audio acceptance application"]
fn packaged_coreclr_audio_preserves_native_and_managed_behavior() {
    qualify(
        TestHost::Player,
        TestRuntime::Coreclr,
        "ACACIA_AUDIO_CORECLR_TEST_PROJECT",
    );
}

#[test]
#[ignore = "builds and executes the packed NativeAOT audio acceptance application"]
fn packaged_nativeaot_audio_preserves_native_and_managed_behavior() {
    qualify(
        TestHost::Player,
        TestRuntime::Nativeaot,
        "ACACIA_AUDIO_AOT_TEST_PROJECT",
    );
}

fn qualify(host: TestHost, runtime: TestRuntime, environment: &str) {
    let directory =
        super::project_support::QualificationDirectory::new(environment, "audio-acceptance");
    let project = &directory.project;
    super::write_project(project);
    add_to_project(project);
    let runner = super::project_support::runner();
    if host == TestHost::Player {
        let discovered = runner
            .discover(project, Default::default())
            .expect("discover audio acceptance cases before packaging");
        assert_eq!(discovered.len(), 4, "{discovered:#?}");
        import_worker::stage_fresh_import_worker(project);
    }
    let mut request = TestRunRequest::new(project);
    request.host = Some(host);
    request.runtime = runtime;
    request.tags = vec!["audio".into(), "offline".into()];
    let report = runner
        .run(&request, |_| {})
        .expect("run native and managed audio acceptance");
    super::check_report(&report, &[TestLanguage::Rust, TestLanguage::Csharp]);
    for result in &report.results {
        assert_eq!(result.descriptor.options.host, host);
        if result.descriptor.language == TestLanguage::Csharp
            && result.descriptor.name == "OfflineRecording"
        {
            let cost = &result
                .observations
                .iter()
                .find(|item| item.name == "stream_profile")
                .expect("managed file and memory streams report native I/O measurements")
                .value;
            assert!(cost["file_calls"].as_u64().unwrap() > 0);
            assert!(cost["file_bytes"].as_u64().unwrap() > 0);
            assert_eq!(cost["memory_calls"], 0);
            assert_eq!(cost["memory_bytes"], 0);
            assert_eq!(cost["cost_resets_verified"], true);
        }
    }
    if host == TestHost::Player {
        let target = acacia_build::TargetPlatform::detect_host();
        let built = project
            .join("builds/tests")
            .join(target.as_str())
            .join("release");
        assert!(built.join("data/runtime.bin").is_file());
        assert!(built.join("data/catalog.bin").is_file());
    }
}

pub(super) fn add_to_project(project: &Path) {
    let manifest = project.join("acacia.toml");
    let source = fs::read_to_string(&manifest).unwrap();
    let mut source = source.replace(
        "\"acacia-script-rs\"",
        "\"acacia-script-rs\", \"acacia-script-cs\"",
    );
    source.push_str("\n[scripting]\nentry_assembly = \"AudioAcceptance\"\n");
    fs::write(manifest, source).unwrap();
    for (name, source) in [
        (
            "AudioAcceptance.csproj",
            include_str!("AudioAcceptance.csproj"),
        ),
        (
            "Tests/ManagedOfflineAudio.cs",
            include_str!("ManagedOfflineAudio.cs"),
        ),
        ("Tests/WaveSamples.cs", include_str!("WaveSamples.cs")),
        ("Tests/StreamProfile.cs", include_str!("StreamProfile.cs")),
    ] {
        let path = project.join("assets/scripts/csharp").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    fs::write(
        project.join("global.json"),
        acacia_scripting_build::pinned_global_json(),
    )
    .unwrap();
}
