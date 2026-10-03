use super::*;
use crate::verify::{
    cache::{StepCache, StepCacheEntry},
    evidence::{EvidencePolicy, RequiredCapability},
    options::{VerifyMode, VerifyTier},
    report::{format_step_report, format_summary, StepReport, VerifySummary},
    runner::run_or_reuse_step,
    step::StepRunConfig,
};
use std::{collections::BTreeMap, path::PathBuf, time::Duration};

const TARGET_DEVICES: [(&str, &str); 3] = [
    ("android", ANDROID_DEVICE_ID_ENV),
    ("ios", IOS_DEVICE_ID_ENV),
    ("windows", WINDOWS_DEVICE_ID_ENV),
];

fn target_device_step(target: &'static str) -> Step {
    Step::command(
        "fixture.target-device",
        "target-device fixture",
        "true",
        Vec::new(),
    )
    .with_env("ACACIA_REQUIRE_TARGET_DEVICE", "1")
    .with_env("ACACIA_ACCEPTANCE_TARGET", target)
}

fn preflight_target_device_step(
    step: Step,
    environment: impl FnMut(&'static str) -> Option<OsString>,
) -> Result<BTreeMap<String, String>, StepOutcome> {
    let root = tempfile::tempdir().unwrap();
    step.validate_required_artifacts_and_capability_with(
        root.path(),
        CapabilityProbes {
            gpu: || panic!("unexpected GPU probe"),
            network: || panic!("unexpected network probe"),
            av1_video_decode: || panic!("unexpected AV1 video decode probe"),
            apple_av1_hardware_decode: || panic!("unexpected Apple AV1 probe"),
            audio_output: || panic!("unexpected audio output probe"),
        },
        environment,
    )
}

fn capability_step(capability: RequiredCapabilityKind) -> Step {
    Step::command(
        "fixture.capability",
        "capability fixture",
        "rustc",
        vec!["--version"],
    )
    .with_evidence(EvidencePolicy::RequiredCapability(RequiredCapability {
        capability,
        oracle: Box::new(EvidencePolicy::MaintenanceCommand),
    }))
}

#[test]
fn capability_names_are_closed_and_canonical() {
    let names = [
        (RequiredCapabilityKind::GpuAdapter, "gpu-adapter"),
        (
            RequiredCapabilityKind::Av1VideoDecodeQueue,
            "av1-video-decode-queue",
        ),
        (
            RequiredCapabilityKind::AppleHardwareAv1Decoder,
            "apple-hardware-av1-decoder",
        ),
        (RequiredCapabilityKind::BrowserRunner, "browser-runner"),
        (
            RequiredCapabilityKind::AudioOutputDevice,
            "audio-output-device",
        ),
        (RequiredCapabilityKind::MetalToolchain, "metal-toolchain"),
        (RequiredCapabilityKind::LinuxKdeGui, "linux-kde-gui"),
        (RequiredCapabilityKind::MacOsGui, "macos-gui"),
        (
            RequiredCapabilityKind::MacOsCodesignHdiutil,
            "macos-codesign-hdiutil",
        ),
        (RequiredCapabilityKind::UnixTar, "unix-tar"),
        (RequiredCapabilityKind::LinuxX86_64Host, "linux-x86_64-host"),
        (
            RequiredCapabilityKind::LinuxNetworkIsolation,
            "linux-network-isolation",
        ),
        (
            RequiredCapabilityKind::PackedPlayerHost,
            "packed-player-host",
        ),
    ];
    for (capability, name) in names {
        assert_eq!(capability.as_str(), name);
    }
}

#[test]
fn required_capability_steps_never_reuse_cached_evidence() {
    let root = tempfile::tempdir().unwrap();
    let step = capability_step(RequiredCapabilityKind::BrowserRunner);
    let mut cache = StepCache::load(root.path());
    cache.record_with_artifacts(
        step.id.as_str(),
        &step.evidence_policy.descriptor(),
        "fp",
        BTreeMap::new(),
    );

    assert!(!step.cache_eligible());
    let report = run_or_reuse_step(
        &step,
        root.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(root.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert_ne!(report.outcome, StepOutcome::Cached);
}

#[test]
fn only_adapter_absence_is_unavailable() {
    let failure = GpuProbeFailure::new(
        GpuProbeFailureClass::AdapterUnavailable,
        "injected missing adapter",
    );
    let CapabilityPreflight::Unavailable(reason) = classify_gpu_adapter(Err(failure)) else {
        panic!("adapter absence must be unavailable");
    };
    assert!(reason.contains("class=adapter-unavailable"));
    assert!(reason.contains("injected missing adapter"));
}

#[test]
fn probe_and_initialization_defects_are_failures() {
    for class in [
        GpuProbeFailureClass::BackendUnavailable,
        GpuProbeFailureClass::AdapterEnumerationFailed,
        GpuProbeFailureClass::DeviceRequestFailed,
        GpuProbeFailureClass::InitializationFailed,
    ] {
        let failure = GpuProbeFailure::new(class, "injected probe defect");
        let CapabilityPreflight::Failed(reason) = classify_gpu_adapter(Err(failure)) else {
            panic!("{class:?} must fail");
        };
        assert!(reason.contains(class.as_str()));
        assert!(reason.contains("injected probe defect"));
    }
}

#[test]
fn successful_gpu_probe_runs_the_child_test() {
    assert_eq!(classify_gpu_adapter(Ok(())), CapabilityPreflight::Ready);
    assert_eq!(CapabilityPreflight::Ready.into_outcome(), None);
}

#[test]
fn packed_player_claimed_hosts_are_ready() {
    for host in ["aarch64-apple-darwin", "x86_64-unknown-linux-gnu"] {
        assert_eq!(
            packed_player_host_preflight_for(Some(host)),
            CapabilityPreflight::Ready
        );
    }
}

#[test]
fn packed_player_unclaimed_host_is_unavailable_with_wanted_rows() {
    let CapabilityPreflight::Unavailable(reason) =
        packed_player_host_preflight_for(Some("x86_64-pc-windows-msvc"))
    else {
        panic!("an unclaimed packed-player host must be unavailable");
    };

    assert!(reason.contains("aarch64-apple-darwin"));
    assert!(reason.contains("x86_64-unknown-linux-gnu"));
    assert!(reason.contains("x86_64-pc-windows-msvc"));
}

#[test]
fn packed_player_unclaimed_triple_still_names_the_running_host() {
    let CapabilityPreflight::Unavailable(reason) = packed_player_host_preflight_for(None) else {
        panic!("a host outside the claimed triples must be unavailable");
    };

    assert!(reason.contains("aarch64-apple-darwin"));
    assert!(reason.contains("x86_64-unknown-linux-gnu"));
    assert!(reason.contains(std::env::consts::OS));
    assert!(reason.contains(std::env::consts::ARCH));
}

#[test]
fn audio_output_probe_controls_capability_availability() {
    let mut environment = |name| panic!("unexpected environment lookup: {name}");
    assert_eq!(
        preflight_with(
            RequiredCapabilityKind::AudioOutputDevice,
            || panic!("unexpected GPU probe"),
            || panic!("unexpected network probe"),
            || panic!("unexpected AV1 video decode probe"),
            || panic!("unexpected Apple AV1 probe"),
            || Ok(()),
            &mut environment,
        ),
        CapabilityPreflight::Ready
    );

    let CapabilityPreflight::Unavailable(reason) = preflight_with(
        RequiredCapabilityKind::AudioOutputDevice,
        || panic!("unexpected GPU probe"),
        || panic!("unexpected network probe"),
        || panic!("unexpected AV1 video decode probe"),
        || panic!("unexpected Apple AV1 probe"),
        || Err("injected missing output device".to_owned()),
        &mut environment,
    ) else {
        panic!("audio output probe failure must make the capability unavailable");
    };
    assert!(reason.contains("audio-output-device"));
    assert!(reason.contains("injected missing output device"));
}

#[test]
fn capabilities_without_probes_do_not_invoke_hardware_probes() {
    for capability in [
        RequiredCapabilityKind::MetalToolchain,
        RequiredCapabilityKind::LinuxKdeGui,
        RequiredCapabilityKind::MacOsGui,
        RequiredCapabilityKind::MacOsCodesignHdiutil,
        RequiredCapabilityKind::UnixTar,
        RequiredCapabilityKind::LinuxX86_64Host,
        RequiredCapabilityKind::LinuxNetworkIsolation,
    ] {
        let mut environment = |name| panic!("unexpected environment lookup: {name}");
        assert_eq!(
            preflight_with(
                capability,
                || panic!("unexpected GPU probe"),
                || Ok(()),
                || panic!("unexpected AV1 video decode probe"),
                || panic!("unexpected Apple AV1 probe"),
                || panic!("unexpected audio output probe"),
                &mut environment,
            ),
            CapabilityPreflight::Ready
        );
    }
}

#[test]
fn network_isolation_probe_failure_is_unavailable() {
    let mut environment = |name| panic!("unexpected environment lookup: {name}");
    let CapabilityPreflight::Unavailable(reason) = preflight_with(
        RequiredCapabilityKind::LinuxNetworkIsolation,
        || panic!("unexpected GPU probe"),
        || Err("injected netem denial".to_string()),
        || panic!("unexpected AV1 video decode probe"),
        || panic!("unexpected Apple AV1 probe"),
        || panic!("unexpected audio output probe"),
        &mut environment,
    ) else {
        panic!("network isolation probe failure must be unavailable");
    };
    assert!(reason.contains("injected netem denial"));
}

#[test]
fn av1_video_decode_queue_capability_is_ready_when_the_selected_adapter_reports_it() {
    let root = tempfile::tempdir().unwrap();
    let result = capability_step(RequiredCapabilityKind::Av1VideoDecodeQueue)
        .validate_required_artifacts_and_capability_with(
            root.path(),
            CapabilityProbes {
                gpu: || panic!("unexpected GPU adapter probe"),
                network: || panic!("unexpected network probe"),
                av1_video_decode: || Ok(Some(true)),
                apple_av1_hardware_decode: || panic!("unexpected Apple AV1 probe"),
                audio_output: || panic!("unexpected audio output probe"),
            },
            |_| panic!("unexpected environment lookup"),
        );

    assert!(result.is_ok());
}

#[test]
fn av1_video_decode_queue_capability_is_unavailable_when_absent_or_unsurfaced() {
    for support in [Some(false), None] {
        let root = tempfile::tempdir().unwrap();
        let Err(StepOutcome::Unavailable(reason)) =
            capability_step(RequiredCapabilityKind::Av1VideoDecodeQueue)
                .validate_required_artifacts_and_capability_with(
                    root.path(),
                    CapabilityProbes {
                        gpu: || panic!("unexpected GPU adapter probe"),
                        network: || panic!("unexpected network probe"),
                        av1_video_decode: || Ok(support),
                        apple_av1_hardware_decode: || panic!("unexpected Apple AV1 probe"),
                        audio_output: || panic!("unexpected audio output probe"),
                    },
                    |_| panic!("unexpected environment lookup"),
                )
        else {
            panic!("an absent AV1 video decode queue must be unavailable");
        };

        assert!(reason.contains("av1-video-decode-queue"));
        assert!(reason.contains(if support.is_some() {
            "exposes no AV1"
        } else {
            "does not surface video decode profiles"
        }));
    }
}

#[test]
fn apple_hardware_av1_decoder_capability_is_ready_when_videotoolbox_reports_it() {
    let root = tempfile::tempdir().unwrap();
    let result = capability_step(RequiredCapabilityKind::AppleHardwareAv1Decoder)
        .validate_required_artifacts_and_capability_with(
            root.path(),
            CapabilityProbes {
                gpu: || panic!("unexpected GPU adapter probe"),
                network: || panic!("unexpected network probe"),
                av1_video_decode: || panic!("unexpected AV1 video decode probe"),
                apple_av1_hardware_decode: || Some(true),
                audio_output: || panic!("unexpected audio output probe"),
            },
            |_| panic!("unexpected environment lookup"),
        );

    assert!(result.is_ok());
}

#[test]
fn apple_hardware_av1_decoder_capability_is_unavailable_without_decoder_or_apple_host() {
    for support in [Some(false), None] {
        let root = tempfile::tempdir().unwrap();
        let Err(StepOutcome::Unavailable(reason)) =
            capability_step(RequiredCapabilityKind::AppleHardwareAv1Decoder)
                .validate_required_artifacts_and_capability_with(
                    root.path(),
                    CapabilityProbes {
                        gpu: || panic!("unexpected GPU adapter probe"),
                        network: || panic!("unexpected network probe"),
                        av1_video_decode: || panic!("unexpected AV1 video decode probe"),
                        apple_av1_hardware_decode: || support,
                        audio_output: || panic!("unexpected audio output probe"),
                    },
                    |_| panic!("unexpected environment lookup"),
                )
        else {
            panic!("an absent Apple hardware AV1 decoder must be unavailable");
        };

        assert!(reason.contains("apple-hardware-av1-decoder"));
        assert!(reason.contains(if support.is_some() {
            "VideoToolbox reports no hardware AV1 decoder"
        } else {
            "not an Apple host"
        }));
    }
}

#[test]
fn configured_browser_runner_capability_is_ready() {
    let root = tempfile::tempdir().unwrap();
    let result = capability_step(RequiredCapabilityKind::BrowserRunner)
        .validate_required_artifacts_and_capability_with(
            root.path(),
            CapabilityProbes {
                gpu: || panic!("unexpected GPU adapter probe"),
                network: || panic!("unexpected network probe"),
                av1_video_decode: || panic!("unexpected AV1 video decode probe"),
                apple_av1_hardware_decode: || panic!("unexpected Apple AV1 probe"),
                audio_output: || panic!("unexpected audio output probe"),
            },
            |name| {
                assert_eq!(name, BROWSER_RUNNER_PATH_ENV);
                Some(OsString::from("/configured/browser-runner"))
            },
        );

    assert!(result.is_ok());
}

#[test]
fn unconfigured_browser_runner_capability_is_unavailable() {
    let root = tempfile::tempdir().unwrap();
    let Err(StepOutcome::Unavailable(reason)) =
        capability_step(RequiredCapabilityKind::BrowserRunner)
            .validate_required_artifacts_and_capability_with(
                root.path(),
                CapabilityProbes {
                    gpu: || panic!("unexpected GPU adapter probe"),
                    network: || panic!("unexpected network probe"),
                    av1_video_decode: || panic!("unexpected AV1 video decode probe"),
                    apple_av1_hardware_decode: || panic!("unexpected Apple AV1 probe"),
                    audio_output: || panic!("unexpected audio output probe"),
                },
                |name| {
                    assert_eq!(name, BROWSER_RUNNER_PATH_ENV);
                    None
                },
            )
    else {
        panic!("an unconfigured browser runner must be unavailable");
    };

    assert!(reason.contains(BROWSER_RUNNER_PATH_ENV));
}

#[test]
fn empty_browser_runner_configuration_fails_preflight() {
    let root = tempfile::tempdir().unwrap();
    let Err(StepOutcome::Failed(reason)) = capability_step(RequiredCapabilityKind::BrowserRunner)
        .validate_required_artifacts_and_capability_with(
            root.path(),
            CapabilityProbes {
                gpu: || panic!("unexpected GPU adapter probe"),
                network: || panic!("unexpected network probe"),
                av1_video_decode: || panic!("unexpected AV1 video decode probe"),
                apple_av1_hardware_decode: || panic!("unexpected Apple AV1 probe"),
                audio_output: || panic!("unexpected audio output probe"),
            },
            |name| {
                assert_eq!(name, BROWSER_RUNNER_PATH_ENV);
                Some(OsString::new())
            },
        )
    else {
        panic!("an empty browser runner path must fail preflight");
    };

    assert!(reason.contains(BROWSER_RUNNER_PATH_ENV));
    assert!(reason.contains("empty"));
}

#[test]
fn target_device_capability_is_ready_when_its_device_is_set() {
    for (target, variable) in TARGET_DEVICES {
        let result = preflight_target_device_step(target_device_step(target), |name| {
            assert_eq!(
                name, variable,
                "{target} must read only its own device variable"
            );
            Some(OsString::from("device-01"))
        });
        assert!(result.is_ok(), "{target} device must be ready");
    }
}

#[test]
fn unset_target_device_is_unavailable_with_one_fixed_hint_per_target() {
    for (target, expected) in [
        (
            "android",
            "required target-device capability is unavailable: \
             ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID is not set; boot an Android emulator and export \
             its adb serial (on Linux: containers/android/run up, then run inside \
             containers/fedora/run)",
        ),
        (
            "ios",
            "required target-device capability is unavailable: ACACIA_ACCEPTANCE_IOS_DEVICE_ID \
             is not set; boot an iOS simulator and export its UDID",
        ),
        (
            "windows",
            "required target-device capability is unavailable: \
             ACACIA_ACCEPTANCE_WINDOWS_DEVICE_ID is not set",
        ),
    ] {
        let Err(StepOutcome::Unavailable(reason)) =
            preflight_target_device_step(target_device_step(target), |_| None)
        else {
            panic!("an unset {target} device must be unavailable");
        };
        assert_eq!(reason, expected);
        assert!(!reason.contains("containers/macos"), "{reason}");
    }
}

#[test]
fn empty_target_device_id_fails_preflight() {
    for (target, variable) in TARGET_DEVICES {
        let Err(StepOutcome::Failed(reason)) =
            preflight_target_device_step(target_device_step(target), |_| Some(OsString::new()))
        else {
            panic!("an empty {target} device ID must fail");
        };
        assert!(reason.contains(variable), "{reason}");
        assert!(reason.contains("empty"), "{reason}");
    }
}

#[test]
fn target_device_step_without_a_device_target_fails_preflight() {
    let untargeted = Step::command("fixture.untargeted", "untargeted", "true", Vec::new())
        .with_env("ACACIA_REQUIRE_TARGET_DEVICE", "1");
    for (step, expected) in [
        (untargeted, "ACACIA_ACCEPTANCE_TARGET"),
        (target_device_step("web-wasm32"), "web-wasm32"),
    ] {
        let Err(StepOutcome::Failed(reason)) =
            preflight_target_device_step(step, |name| panic!("unexpected lookup: {name}"))
        else {
            panic!("a target-device step without a device target must fail");
        };
        assert!(reason.contains(expected), "{reason}");
    }
}

#[test]
fn steps_without_target_device_marker_do_not_read_target_device_environment() {
    let root = tempfile::tempdir().unwrap();
    let step = Step::command("fixture.command", "command fixture", "true", Vec::new());

    assert!(step
        .validate_required_artifacts_and_capability_with(
            root.path(),
            CapabilityProbes {
                gpu: || panic!("unexpected GPU probe"),
                network: || panic!("unexpected network probe"),
                av1_video_decode: || panic!("unexpected AV1 video decode probe"),
                apple_av1_hardware_decode: || panic!("unexpected Apple AV1 probe"),
                audio_output: || panic!("unexpected audio output probe"),
            },
            |_| panic!("unexpected target-device environment lookup"),
        )
        .is_ok());
}

#[test]
fn report_marks_an_unavailable_capability_step_as_not_run_with_its_reason() {
    let report = |id: &str, name: &str, outcome: StepOutcome| StepReport {
        id: id.to_string(),
        name: name.to_string(),
        command: vec!["true".to_string()],
        evidence_policy: "required-capability".to_string(),
        optional_capability: false,
        evidence: None,
        duration: Duration::from_millis(2),
        outcome,
        stdout_log: None,
        stderr_log: None,
    };
    let passed = report("fixture.passed", "passing fixture", StepOutcome::Passed);
    let reason = "required browser-runner capability is unavailable";
    let unavailable = report(
        "fixture.unavailable",
        "unavailable fixture",
        StepOutcome::Unavailable(reason.to_string()),
    );

    let passed_line = format_step_report(&passed, 1, 2);
    let unavailable_line = format_step_report(&unavailable, 2, 2);
    assert!(passed_line.starts_with("[1/2] passed"));
    assert!(!passed_line.contains("not run"));
    assert!(unavailable_line.starts_with("[2/2] unavailable (not run)"));
    assert!(unavailable_line.contains(reason));
    assert!(!unavailable_line.contains("] passed"));

    let summary = VerifySummary {
        tier: VerifyTier::AllAvailable,
        mode: VerifyMode::Check,
        duration: Duration::from_millis(4),
        log_dir: PathBuf::from("target/logs"),
        reports: vec![passed, unavailable],
    };
    let human_summary = format_summary(&summary);
    assert!(human_summary.starts_with("check all completed with 1 unavailable step not run"));
    assert!(human_summary.contains(&format!("fixture.unavailable: {reason}")));

    let json = summary.to_json();
    assert_eq!(json["executedPassedSteps"], 1);
    assert_eq!(json["unavailableSteps"], 1);
    assert_eq!(json["steps"][0]["status"], "passed");
    assert_eq!(json["steps"][1]["status"], "unavailable");
    assert_eq!(json["steps"][1]["detail"], reason);
    assert!(json["steps"][1]["evidence"].is_null());
}

#[test]
fn required_artifact_failure_precedes_gpu_unavailability() {
    let root = tempfile::tempdir().unwrap();
    let step = Step::command("fixture.gpu", "GPU fixture", "true", Vec::new())
        .with_evidence(EvidencePolicy::RequiredCapability(RequiredCapability {
            capability: RequiredCapabilityKind::GpuAdapter,
            oracle: Box::new(EvidencePolicy::MaintenanceCommand),
        }))
        .requiring_workspace_executable("target/missing-fixture");
    let Err(StepOutcome::Failed(reason)) = step.validate_required_artifacts_and_capability_with(
        root.path(),
        CapabilityProbes {
            gpu: || panic!("GPU probe must not run before required artifact validation"),
            network: || panic!("network probe must not run before required artifact validation"),
            av1_video_decode: || {
                panic!("AV1 video decode probe must not run before required artifact validation")
            },
            apple_av1_hardware_decode: || {
                panic!("Apple AV1 probe must not run before required artifact validation")
            },
            audio_output: || {
                panic!("audio output probe must not run before required artifact validation")
            },
        },
        |_| panic!("environment lookup must not run before required artifact validation"),
    ) else {
        panic!("missing required artifact must fail");
    };
    assert!(reason.contains("required artifact is invalid"));
    assert!(reason.contains("target/missing-fixture"));
}

#[test]
fn capability_outcome_reports_the_preflight_without_required_artifacts() {
    let plain = Step::command("fixture.plain", "plain fixture", "true", Vec::new())
        .requiring_workspace_executable("target/missing-fixture");
    assert_eq!(plain.capability_outcome(), None);
    let Some(StepOutcome::Failed(reason)) = target_device_step("nowhere").capability_outcome()
    else {
        panic!("a step naming no target device must fail its preflight");
    };
    assert!(reason.contains("names no target device"));
}
