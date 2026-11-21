use std::{env, fs, path::Path};

use acacia_test::{TestHost, TestLanguage};
use acacia_test_runner::{TestRunRequest, TestRuntime, TestTarget};

use acacia_test_runner::stage_fresh_import_worker;

#[test]
#[ignore = "builds the production CoreCLR macOS app and opens silent PHASE/CoreAudio output"]
fn packaged_coreclr_phase_output() {
    qualify(TestTarget::Native, TestRuntime::Coreclr, false);
}

#[test]
#[ignore = "builds the production NativeAOT macOS app and opens silent PHASE/CoreAudio output"]
fn packaged_nativeaot_phase_output() {
    qualify(TestTarget::Native, TestRuntime::Nativeaot, false);
}

#[test]
#[ignore = "installs the production NativeAOT app on an explicitly selected owned iOS simulator"]
fn packaged_ios_simulator_phase_output() {
    qualify(TestTarget::IosSimulator, TestRuntime::Nativeaot, false);
}

#[test]
#[ignore = "opens the microphone and PHASE/CoreAudio output in a production CoreCLR macOS app"]
fn packaged_coreclr_phase_duplex() {
    qualify(TestTarget::Native, TestRuntime::Coreclr, true);
}

#[test]
#[ignore = "opens the microphone and PHASE/CoreAudio output in a production NativeAOT macOS app"]
fn packaged_nativeaot_phase_duplex() {
    qualify(TestTarget::Native, TestRuntime::Nativeaot, true);
}

#[test]
#[ignore = "runs duplex and injected AVAudioSession recovery on an explicitly selected owned simulator"]
fn packaged_ios_simulator_phase_duplex() {
    qualify(TestTarget::IosSimulator, TestRuntime::Nativeaot, true);
}

fn qualify(target: TestTarget, runtime: TestRuntime, duplex: bool) {
    let directory = super::project_support::QualificationDirectory::new(
        "ACACIA_AUDIO_APPLE_TEST_PROJECT",
        "audio-acceptance",
    );
    write_project(&directory.project, target);
    let runner = super::project_support::runner();
    let cases = runner
        .discover(&directory.project, Default::default())
        .expect("discover native and managed Apple audio cases");
    for selection in ["apple-output", "apple-duplex"] {
        assert_eq!(
            cases
                .iter()
                .filter(|case| case.options.tags.iter().any(|tag| tag == selection))
                .count(),
            2
        );
    }
    stage_fresh_import_worker(&directory.project);
    let mut request = TestRunRequest::new(&directory.project);
    request.host = Some(TestHost::Player);
    request.runtime = runtime;
    request.target = target;
    request.tags = vec![
        "audio".into(),
        if duplex {
            "apple-duplex".into()
        } else {
            "apple-output".into()
        },
    ];
    if target == TestTarget::IosSimulator {
        request.grant_microphone = duplex;
        request.device = Some(
            env::var("ACACIA_AUDIO_APPLE_TEST_DEVICE")
                .expect("select an owned simulator explicitly with ACACIA_AUDIO_APPLE_TEST_DEVICE"),
        );
    }
    let report = runner
        .run(&request, |_| {})
        .expect("run packaged PHASE acceptance");
    println!(
        "Packaged PHASE acceptance report: {}",
        report.artifact_root.display()
    );
    assert_eq!(report.results.len(), 2, "{report:#?}");
    assert!(
        report.results.iter().all(|result| result.passed()),
        "{report:#?}"
    );
    for language in [TestLanguage::Rust, TestLanguage::Csharp] {
        assert_eq!(
            report
                .results
                .iter()
                .filter(|case| case.descriptor.language == language)
                .count(),
            1
        );
    }
    for result in &report.results {
        assert!(result.passed(), "{result:#?}");
        assert_eq!(result.descriptor.options.host, TestHost::Player);
        let observation = |name: &str| {
            &result
                .observations
                .iter()
                .find(|value| value.name == name)
                .unwrap_or_else(|| panic!("missing {name}: {result:#?}"))
                .value
        };
        let capability = observation("capability");
        assert_eq!(capability["compiled"], true);
        assert_eq!(capability["output"], true);
        assert_eq!(capability["input"], false);
        assert_eq!(
            capability["available"], true,
            "this lane requires supported PHASE output; unavailable OS/API is untested playback coverage"
        );
        let routes: Vec<_> = result
            .observations
            .iter()
            .filter(|item| item.name == "output")
            .collect();
        assert_eq!(routes.len(), 3);
        for (route, backend) in routes.iter().zip(["phase", "coreaudio", "phase"]) {
            assert_eq!(route.value["backend"], backend);
            assert!(route.value["sample_rate"].as_u64().unwrap() > 0);
            assert!(route.value["channels"].as_u64().unwrap() > 0);
            assert!(route.value["latency_frames"].as_u64().unwrap() > 0);
        }
        assert!(observation("recording")["frames"].as_u64().unwrap() >= 2048);
        assert_eq!(observation("recording")["dropped_frames"], 0);
        assert_eq!(observation("recording")["signal_verified"], true);
        assert_eq!(observation("switch")["manual_frames"], 137);
        assert_eq!(observation("switch")["clock_preserved"], true);
        assert_eq!(observation("cleanup")["voice_released"], true);
        assert_eq!(observation("cleanup")["device_open"], false);
        assert!(observation("notices")["changed"].as_u64().unwrap() >= 3);
        let injected_recovery = duplex
            && target == TestTarget::IosSimulator
            && result.descriptor.language == TestLanguage::Csharp;
        assert_eq!(
            observation("notices")["failed"],
            if injected_recovery { 2 } else { 0 }
        );
        if injected_recovery {
            let recoveries: Vec<_> = result
                .observations
                .iter()
                .filter(|item| item.name == "output_recovery")
                .collect();
            assert_eq!(recoveries.len(), 2);
            for (recovery, phase) in recoveries.iter().zip(["route_loss", "media_reset"]) {
                assert_eq!(recovery.value["phase"], phase);
                assert_eq!(recovery.value["loss_notices"], 1);
                assert_eq!(recovery.value["replacement_observed"], true);
                assert_eq!(
                    recovery.value["loss_error"],
                    "audio output stopped; attempting device recovery"
                );
                assert_eq!(recovery.value["output_error_cleared"], true);
                assert_eq!(recovery.value["capture_active"], true);
            }
        }
        if duplex {
            assert!(observation("input_recording")["frames"].as_u64().unwrap() >= 2048);
            assert_eq!(observation("input_recording")["dropped_frames"], 0);
            assert_eq!(observation("input_recording")["finished"], true);
            assert_eq!(observation("input_suspension")["verified"], true);
            assert_eq!(observation("cleanup")["capture_closed"], true);
            for phase in ["initial", "after_coreaudio", "after_phase"] {
                let capture = result
                    .observations
                    .iter()
                    .find(|item| item.name == "input" && item.value["phase"] == phase)
                    .unwrap_or_else(|| panic!("missing capture for {phase}: {result:#?}"));
                assert!(capture.value["frames"].as_u64().unwrap() > 0);
                assert_eq!(capture.value["suspended"], false);
                if target == TestTarget::IosSimulator {
                    assert_eq!(capture.value["raw_processing_verified"], true);
                }
            }
            if target == TestTarget::IosSimulator {
                let processing: Vec<_> = result
                    .observations
                    .iter()
                    .filter(|item| item.name == "processing")
                    .collect();
                let support = observation("processing_support");
                assert_eq!(support["acoustic_coverage"], "untested");
                let gain = support["agc_state"].as_str().unwrap();
                let confirmed = support["agc_readback_confirmed"].as_bool().unwrap();
                assert_eq!(confirmed, gain != "unknown");
                let mut expected = vec![
                    ("strict_raw", "disabled", "disabled"),
                    ("preferred_fallback", "disabled", "disabled"),
                    ("raw_survives_conflict", "disabled", "disabled"),
                    ("voice_processing", "enabled", gain),
                ];
                if confirmed {
                    assert!(matches!(gain, "enabled" | "disabled"));
                    expected.extend([
                        ("voice_without_gain", "enabled", "disabled"),
                        ("voice_with_gain", "enabled", "enabled"),
                    ]);
                } else {
                    let rejected: Vec<_> = result
                        .observations
                        .iter()
                        .filter(|item| item.name == "processing_requirement")
                        .collect();
                    assert_eq!(rejected.len(), 2);
                    for (item, requested) in rejected.iter().zip(["disabled", "enabled"]) {
                        assert_eq!(item.value["requested"], requested);
                        assert_eq!(item.value["rejected"], true);
                        assert!(item.value["error"].as_str().unwrap().contains(
                            "automatic_gain_control: the device did not confirm the required processing setting"
                        ));
                    }
                }
                expected.push(("raw_restored", "disabled", "disabled"));
                assert_eq!(processing.len(), expected.len());
                for (item, (phase, echo, gain)) in processing.iter().zip(expected) {
                    assert_eq!(item.value["phase"], phase);
                    assert_eq!(item.value["echo_cancellation"], echo);
                    assert_eq!(item.value["noise_suppression"], echo);
                    assert_eq!(item.value["automatic_gain_control"], gain);
                    assert_eq!(item.value["suspended"], false);
                    assert!(item.value["frames"].as_u64().unwrap() >= 2048);
                }
                assert_eq!(observation("processing_conflict")["rejected"], true);
            }
            if target == TestTarget::IosSimulator
                && result.descriptor.language == TestLanguage::Csharp
            {
                let session = observation("session_recovery");
                assert_eq!(session["interruption_cycles"], 2);
                assert_eq!(session["route_loss_cycles"], 1);
                assert_eq!(session["media_reset_cycles"], 1);
                assert_eq!(session["clock_pause_verified"], true);
                assert_eq!(session["capture_suspension_verified"], true);
                assert_eq!(session["voice_preserved"], true);
                assert!(session["transitions"].as_u64().unwrap() >= 8);
            }
        }
    }
    assert!(report.artifact_root.join("results.json").is_file());
    println!(
        "Packaged PHASE acceptance report: {}",
        report.artifact_root.display()
    );
}

fn write_project(project: &Path, target: TestTarget) {
    super::write_project(project);
    super::managed::add_to_project(project);
    let manifest = project.join("acacia.toml");
    let mut text = fs::read_to_string(&manifest).unwrap();
    if target == TestTarget::IosSimulator {
        text = text.replace(
            "\"acacia-audio\"",
            "\"acacia-audio\", \"acacia-platform-ios-sim\"",
        );
    }
    text.push_str("\n[bundle.macos.info_plist]\nNSMicrophoneUsageDescription = \"Validate Acacia audio capture in this acceptance app.\"\n[bundle.ios.info_plist]\nNSMicrophoneUsageDescription = \"Validate Acacia audio capture in this acceptance app.\"\n");
    fs::write(manifest, text).unwrap();
    fs::write(
        project.join("scripts/src/apple.rs"),
        include_str!("apple.rs.in"),
    )
    .unwrap();
    fs::write(
        project.join("scripts/src/apple_capture.rs"),
        include_str!("apple_capture.rs.in"),
    )
    .unwrap();
    fs::write(
        project.join("scripts/src/apple_processing.rs"),
        include_str!("apple_processing.rs.in"),
    )
    .unwrap();
    let script = project.join("scripts/src/lib.rs");
    let mut text = fs::read_to_string(&script).unwrap();
    text.push_str("\n#[cfg(all(feature = \"acacia-tests\", any(target_os = \"macos\", target_os = \"ios\")))]\nmod apple;\n");
    text.push_str("\n#[cfg(all(feature = \"acacia-tests\", any(target_os = \"macos\", target_os = \"ios\")))]\nmod apple_capture;\n");
    text.push_str("\n#[cfg(all(feature = \"acacia-tests\", any(target_os = \"macos\", target_os = \"ios\")))]\nmod apple_processing;\n");
    fs::write(script, text).unwrap();
    fs::write(
        project.join("assets/scripts/csharp/Tests/ManagedAppleAudio.cs"),
        include_str!("ManagedAppleAudio.cs"),
    )
    .unwrap();
    for (name, source) in [
        ("AppleCapture.cs", include_str!("AppleCapture.cs")),
        ("AppleSession.cs", include_str!("AppleSession.cs")),
        ("AppleProcessing.cs", include_str!("AppleProcessing.cs")),
    ] {
        fs::write(
            project.join("assets/scripts/csharp/Tests").join(name),
            source,
        )
        .unwrap();
    }
}
