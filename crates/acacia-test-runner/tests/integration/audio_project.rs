use std::{fs, path::Path};

use acacia_test::TestLanguage;
use acacia_test_runner::{TestRunReport, TestRunRequest};

use crate::support::project as project_support;

#[cfg(target_os = "linux")]
#[path = "audio_project/live.rs"]
mod live;

#[cfg(target_os = "macos")]
#[path = "audio_project/apple.rs"]
mod apple;

#[path = "audio_project/managed.rs"]
mod managed;

#[test]
#[ignore = "builds the audio acceptance project and executes the production native script host"]
fn native_offline_audio_preserves_signals_clocks_recordings_and_cleanup() {
    let directory = project_support::QualificationDirectory::new(
        "ACACIA_AUDIO_TEST_PROJECT",
        "audio-acceptance",
    );
    write_project(&directory.project);
    let mut request = TestRunRequest::new(&directory.project);
    request.tags = vec!["audio".into(), "native".into(), "offline".into()];
    let report = project_support::runner()
        .run(&request, |_| {})
        .expect("run audio acceptance");
    check_report(&report, &[TestLanguage::Rust]);
}

fn check_report(report: &TestRunReport, languages: &[TestLanguage]) {
    assert_eq!(report.results.len(), 2 * languages.len(), "{report:#?}");
    for language in languages {
        assert_eq!(
            report
                .results
                .iter()
                .filter(|result| result.descriptor.language == *language)
                .count(),
            2,
            "missing audio cases for {language:?}: {report:#?}",
        );
    }
    for result in &report.results {
        assert!(result.passed(), "{result:#?}");
        assert!(languages.contains(&result.descriptor.language));
        let observation = |name: &str| {
            &result
                .observations
                .iter()
                .find(|item| item.name == name)
                .unwrap_or_else(|| panic!("missing {name}: {result:#?}"))
                .value
        };
        assert_eq!(observation("environment")["effective"]["mode"], "manual");
        assert_eq!(observation("environment")["hardware_coverage"], "untested");
        assert_eq!(observation("cleanup")["voice_released"], true);
        assert_eq!(observation("cleanup")["device_open"], false);
        assert_eq!(observation("cleanup")["capture_closed"], true);
        assert!(observation("cleanup")["capture_error"].is_null());
        if result.descriptor.language == TestLanguage::Csharp {
            assert_eq!(observation("cleanup")["managed_handles_released"], true);
        }
        if result.descriptor.name == "OfflineRecording" {
            assert_eq!(observation("recording")["dropped_frames"], 0);
            let path = result
                .artifacts
                .iter()
                .find(|path| path.ends_with("capture.wav"))
                .expect("retain the recorded WAV, including its finalized header");
            assert!(fs::metadata(path).unwrap().len() > 44);
        } else {
            assert!(
                observation("signal")["drift_frames"]
                    .as_f64()
                    .unwrap()
                    .abs()
                    < 1e-6
            );
            assert_eq!(observation("signal")["clock_pause_verified"], true);
            let processing = observation("time_pitch");
            assert_eq!(processing["qualities"], 3);
            for field in [
                "tempo_and_pitch_independent",
                "live_controls_rendered",
                "stereo_balance_preserved",
                "effect_pitch_and_removal_rendered",
            ] {
                assert_eq!(processing[field], true, "{field}: {processing}");
            }
        }
    }
    assert!(report.artifact_root.join("results.json").is_file());
    println!(
        "Audio acceptance report: {}",
        report.artifact_root.display()
    );
}

fn write_project(project: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    for directory in ["scripts/src", "assets/worlds", "settings/project"] {
        fs::create_dir_all(project.join(directory)).unwrap();
    }
    for (name, contents) in [
        ("acacia.toml", include_str!("audio_project/acacia.toml")),
        (
            "assets/worlds/audio.acacia",
            include_str!("audio_project/audio.acacia"),
        ),
        (
            "settings/project/audio_mixer.acaciadata",
            include_str!("audio_project/audio_mixer.acaciadata"),
        ),
        (
            "scripts/src/lib.rs",
            include_str!("audio_project/lib.rs.in"),
        ),
        (
            "scripts/src/evidence.rs",
            include_str!("audio_project/evidence.rs.in"),
        ),
        (
            "scripts/src/offline.rs",
            include_str!("audio_project/offline.rs.in"),
        ),
        (
            "scripts/src/time_pitch.rs",
            include_str!("audio_project/time_pitch.rs.in"),
        ),
    ] {
        fs::write(project.join(name), contents).unwrap();
    }
    let mut manifest = String::from(
        "[package]\nname = \"audio-acceptance\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[features]\nacacia-tests = [\"dep:acacia-test\", \"dep:serde_json\", \"dep:tempfile\", \"dep:hound\"]\n[dependencies]\nserde_json = { version = \"1\", optional = true }\ntempfile = { version = \"3\", optional = true }\nhound = { version = \"3.5\", optional = true }\n",
    );
    for name in ["acacia-script-rs", "acacia-audio", "acacia-test"] {
        let path = serde_json::to_string(&root.join("crates").join(name)).unwrap();
        let options = match name {
            "acacia-test" => ", optional = true, features = [\"native\"]",
            "acacia-audio" => ", features = [\"wav\"]",
            _ => "",
        };
        manifest.push_str(&format!("{name} = {{ path = {path}{options} }}\n"));
    }
    acacia_project::cargo_workspace::write_default(project, &["scripts"]).unwrap();
    fs::write(project.join("scripts/Cargo.toml"), manifest).unwrap();
}
