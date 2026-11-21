use super::*;

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn usage() -> String {
    "usage: acacia-dev-probe <gpu-adapter|gpu-bindless-textures|vulkan-av1-decoder|apple-hardware-av1-decoder|\
     audio-output-device|linux-network-isolation|packed-player-host|ios-device|windows-device|\
     linux-kde-gui|macos-gui|chrome-for-testing|qemu|oci-engine|kind|kubectl>"
        .to_owned()
}

#[test]
fn preflight_decisions_map_to_runner_exit_statuses() {
    assert_eq!(
        probe_with(&args(&["gpu-adapter"]), |_| CapabilityPreflight::Ready),
        (0, None)
    );
    assert_eq!(
        probe_with(&args(&["gpu-adapter"]), |_| {
            CapabilityPreflight::Unavailable("no adapter".to_owned())
        }),
        (77, Some("no adapter".to_owned()))
    );
    assert_eq!(
        probe_with(&args(&["gpu-adapter"]), |_| {
            CapabilityPreflight::Failed("broken probe".to_owned())
        }),
        (1, Some("broken probe".to_owned()))
    );
}

#[test]
fn every_kind_name_selects_its_own_probe() {
    for kind in ProbeKind::ALL {
        let mut probed = None;
        let outcome = probe_with(&args(&[kind.name()]), |selected| {
            probed = Some(selected);
            CapabilityPreflight::Ready
        });
        assert_eq!(outcome, (0, None));
        assert_eq!(probed, Some(kind));
    }
    let mut names = ProbeKind::ALL.map(ProbeKind::name).to_vec();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), ProbeKind::ALL.len());
}

#[test]
fn wrong_usage_exits_two_with_the_usage_line_and_probes_nothing() {
    for wrong in [
        args(&[]),
        args(&["gpu-adapter", "audio-output-device"]),
        args(&["no-such-probe"]),
        args(&["metal-toolchain"]),
        args(&["GPU-ADAPTER"]),
    ] {
        assert_eq!(
            probe_with(&wrong, |kind| panic!("unexpected {kind:?} probe")),
            (2, Some(usage())),
            "{wrong:?}"
        );
    }
}

#[test]
fn device_kinds_read_only_their_target_variable() {
    for (target, variable) in [
        (TargetDevice::Ios, IOS_DEVICE_ID_ENV),
        (TargetDevice::Windows, WINDOWS_DEVICE_ID_ENV),
    ] {
        let mut lookups = Vec::new();
        let CapabilityPreflight::Unavailable(reason) =
            preflight_target_device(target, &mut |name| {
                lookups.push(name);
                None
            })
        else {
            panic!("an unset {variable} must be unavailable");
        };
        assert!(
            reason.contains(&format!("{variable} is not set")),
            "{reason}"
        );
        assert_eq!(lookups, [variable]);
        assert_eq!(
            preflight_target_device(target, &mut |_| Some(OsString::new())),
            CapabilityPreflight::Failed(format!(
                "target-device capability preflight failed: {variable} is empty"
            ))
        );
        assert_eq!(
            preflight_target_device(target, &mut |_| Some(OsString::from("device-01"))),
            CapabilityPreflight::Ready
        );
    }
}

#[test]
fn chrome_for_testing_is_unavailable_unset_and_failed_when_misconfigured() {
    use acacia_chrome_for_testing::{PATH_ENV, locate};

    assert_eq!(ProbeKind::ChromeForTesting.name(), "chrome-for-testing");
    let CapabilityPreflight::Unavailable(reason) = classify_chrome_for_testing(locate(None)) else {
        panic!("an unset {PATH_ENV} must be unavailable");
    };
    assert!(
        reason.starts_with("required chrome-for-testing capability is unavailable: "),
        "{reason}"
    );
    assert!(reason.contains(PATH_ENV), "{reason}");

    let directory = tempfile::tempdir().unwrap();
    let nonexistent = directory.path().join("no-such-browser").into_os_string();
    for value in [OsString::new(), nonexistent] {
        let CapabilityPreflight::Failed(reason) = classify_chrome_for_testing(locate(Some(value)))
        else {
            panic!("a misconfigured {PATH_ENV} must fail");
        };
        assert!(
            reason.starts_with("chrome-for-testing capability preflight failed: "),
            "{reason}"
        );
        assert!(reason.contains(PATH_ENV), "{reason}");
    }
    assert_eq!(
        classify_chrome_for_testing(Ok(PathBuf::from("chrome"))),
        CapabilityPreflight::Ready
    );
}

#[test]
fn ui_session_gates_are_unavailable_with_their_reason() {
    assert_eq!(ui_session_preflight(None), CapabilityPreflight::Ready);
    assert_eq!(
        ui_session_preflight(Some("no DISPLAY".to_owned())),
        CapabilityPreflight::Unavailable("no DISPLAY".to_owned())
    );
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
fn packed_player_claimed_hosts_are_ready() {
    for host in [
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-gnu",
        "x86_64-pc-windows-msvc",
    ] {
        assert_eq!(
            packed_player_host_preflight_for(Some(host)),
            CapabilityPreflight::Ready
        );
    }
}

#[test]
fn packed_player_unclaimed_host_is_unavailable_with_wanted_rows() {
    let CapabilityPreflight::Unavailable(reason) =
        packed_player_host_preflight_for(Some("aarch64-linux-android"))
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
fn successful_gpu_probe_runs_the_child_test() {
    assert_eq!(classify_gpu_adapter(Ok(())), CapabilityPreflight::Ready);
}

#[test]
fn audio_output_probe_controls_capability_availability() {
    assert_eq!(
        classify_audio_output_device(Ok(())),
        CapabilityPreflight::Ready
    );

    let CapabilityPreflight::Unavailable(reason) =
        classify_audio_output_device(Err("injected missing output device".to_owned()))
    else {
        panic!("audio output probe failure must make the capability unavailable");
    };
    assert!(reason.contains("audio-output-device"));
    assert!(reason.contains("injected missing output device"));
}

fn exited(code: u8, stderr: &str) -> std::process::Output {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;

    #[cfg(unix)]
    let status = std::process::ExitStatus::from_raw(i32::from(code) << 8);
    #[cfg(windows)]
    let status = std::process::ExitStatus::from_raw(u32::from(code));
    std::process::Output {
        status,
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

#[test]
fn a_tool_is_unavailable_only_when_it_is_not_on_path() {
    use std::io::Error;

    for (kind, tool) in [
        (ProbeKind::Qemu, QEMU),
        (ProbeKind::Kind, KIND),
        (ProbeKind::Kubectl, KUBECTL),
    ] {
        let name = kind.name();
        assert_eq!(
            classify_tool(kind, tool, Ok(exited(0, ""))),
            CapabilityPreflight::Ready
        );
        let CapabilityPreflight::Unavailable(reason) =
            classify_tool(kind, tool, Err(Error::from(ErrorKind::NotFound)))
        else {
            panic!("a missing {} must be unavailable", tool.program);
        };
        assert_eq!(
            reason,
            format!(
                "required {name} capability is unavailable: {} is not on PATH",
                tool.program
            )
        );
        for broken in [
            classify_tool(kind, tool, Ok(exited(1, ""))),
            classify_tool(kind, tool, Err(Error::from(ErrorKind::PermissionDenied))),
        ] {
            let CapabilityPreflight::Failed(reason) = broken else {
                panic!("a {} that does not run must fail", tool.program);
            };
            assert!(
                reason.starts_with(&format!("{name} capability preflight failed: ")),
                "{reason}"
            );
        }
    }
}

#[test]
fn an_oci_engine_is_ready_once_one_answers_info() {
    use std::io::Error;

    assert_eq!(
        classify_oci_engines([
            ("docker", Err(Error::from(ErrorKind::NotFound))),
            ("podman", Ok(exited(0, ""))),
        ]),
        CapabilityPreflight::Ready
    );
    assert_eq!(
        classify_oci_engines([("docker", Ok(exited(0, ""))), ("podman", Ok(exited(0, "")))]),
        CapabilityPreflight::Ready
    );
}

#[test]
fn no_running_oci_engine_is_unavailable_with_what_each_said() {
    use std::io::Error;

    assert_eq!(
        classify_oci_engines([
            (
                "docker",
                Ok(exited(
                    1,
                    "Client:\nCannot connect to the Docker daemon at unix:///var/run/docker.sock.\n"
                ))
            ),
            ("podman", Err(Error::from(ErrorKind::NotFound))),
        ]),
        CapabilityPreflight::Unavailable(format!(
            "required oci-engine capability is unavailable: docker info exited with {}: \
             Cannot connect to the Docker daemon at unix:///var/run/docker.sock.; \
             podman is not on PATH",
            exited(1, "").status
        ))
    );
    let CapabilityPreflight::Failed(reason) = classify_oci_engines([
        ("docker", Err(Error::from(ErrorKind::PermissionDenied))),
        ("podman", Err(Error::from(ErrorKind::NotFound))),
    ]) else {
        panic!("an engine that cannot be started must fail");
    };
    assert!(
        reason.starts_with("oci-engine capability preflight failed: could not run docker: "),
        "{reason}"
    );
}

#[test]
fn network_isolation_probe_failure_is_unavailable() {
    let CapabilityPreflight::Unavailable(reason) =
        classify_network_isolation(Err("injected netem denial".to_owned()))
    else {
        panic!("network isolation probe failure must be unavailable");
    };
    assert!(reason.contains("injected netem denial"));
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn vulkan_av1_decoder_capability_is_ready_when_the_decoder_accepts_the_adapter() {
    assert_eq!(
        classify_vulkan_av1_decoder(Ok(Ok(()))),
        CapabilityPreflight::Ready
    );
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn vulkan_av1_decoder_capability_is_unavailable_with_the_decoders_device_reason() {
    let CapabilityPreflight::Unavailable(reason) = classify_vulkan_av1_decoder(Ok(Err(
        acacia_video::Unsupported::NoDeviceSupport("injected decode-only queue family".to_owned()),
    ))) else {
        panic!("a device the decoder declines must be unavailable");
    };
    assert!(
        reason.starts_with("required vulkan-av1-decoder capability is unavailable: "),
        "{reason}"
    );
    assert!(
        reason.contains("injected decode-only queue family"),
        "{reason}"
    );

    let failure = GpuProbeFailure::new(
        GpuProbeFailureClass::AdapterUnavailable,
        "injected missing adapter",
    );
    let CapabilityPreflight::Unavailable(reason) = classify_vulkan_av1_decoder(Err(failure)) else {
        panic!("adapter absence must be unavailable");
    };
    assert!(reason.contains("class=adapter-unavailable"), "{reason}");
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn vulkan_av1_decoder_preflight_fails_when_the_probe_asks_wrongly_or_the_adapter_breaks() {
    let CapabilityPreflight::Failed(reason) = classify_vulkan_av1_decoder(Ok(Err(
        acacia_video::Unsupported::Codec(acacia_video::VideoCodec::Vp9),
    ))) else {
        panic!("a request the decoder refuses for its codec is the probe's defect");
    };
    assert!(
        reason.starts_with("vulkan-av1-decoder capability preflight failed: "),
        "{reason}"
    );

    let failure = GpuProbeFailure::new(
        GpuProbeFailureClass::DeviceRequestFailed,
        "injected device defect",
    );
    let CapabilityPreflight::Failed(reason) = classify_vulkan_av1_decoder(Err(failure)) else {
        panic!("a device request defect must fail");
    };
    assert!(reason.contains("injected device defect"), "{reason}");
}

#[test]
fn a_host_that_requires_av1_decode_fails_where_the_decoder_is_unavailable() {
    let unavailable = || {
        CapabilityPreflight::Unavailable(
            "required vulkan-av1-decoder capability is unavailable: injected decline".to_owned(),
        )
    };
    for optional in [None, Some(OsStr::new("0"))] {
        assert_eq!(require_av1_decode(optional, unavailable()), unavailable());
    }
    assert_eq!(
        require_av1_decode(Some(OsStr::new("1")), unavailable()),
        CapabilityPreflight::Failed(
            "ACACIA_REQUIRE_AV1_DECODE=1 but required vulkan-av1-decoder capability is \
             unavailable: injected decline"
                .to_owned()
        )
    );
    for requirement in [None, Some(OsStr::new("0")), Some(OsStr::new("1"))] {
        assert_eq!(
            require_av1_decode(requirement, CapabilityPreflight::Ready),
            CapabilityPreflight::Ready
        );
        let broken = || CapabilityPreflight::Failed("injected probe defect".to_owned());
        assert_eq!(require_av1_decode(requirement, broken()), broken());
    }
}

#[test]
fn an_unreadable_av1_decode_requirement_fails_whatever_the_probe_found() {
    for preflight in [
        CapabilityPreflight::Ready,
        CapabilityPreflight::Unavailable("injected decline".to_owned()),
    ] {
        let CapabilityPreflight::Failed(reason) =
            require_av1_decode(Some(OsStr::new("yes")), preflight)
        else {
            panic!("a requirement that is not unset, 0 or 1 must fail");
        };
        assert_eq!(
            reason,
            "ACACIA_REQUIRE_AV1_DECODE must be unset, '0', or '1', but was \"yes\""
        );
    }
}

#[test]
fn apple_hardware_av1_decoder_capability_is_ready_when_videotoolbox_reports_it() {
    assert_eq!(
        classify_apple_av1_hardware_decoder(Some(true)),
        CapabilityPreflight::Ready
    );
}

#[test]
fn apple_hardware_av1_decoder_capability_is_unavailable_without_decoder_or_apple_host() {
    for support in [Some(false), None] {
        let CapabilityPreflight::Unavailable(reason) = classify_apple_av1_hardware_decoder(support)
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
fn unset_target_device_is_unavailable_with_one_fixed_hint_per_target() {
    for (target, expected) in [
        (
            TargetDevice::Ios,
            "required target-device capability is unavailable: ACACIA_ACCEPTANCE_IOS_DEVICE_ID \
             is not set; boot an iOS simulator and export its UDID",
        ),
        (
            TargetDevice::Windows,
            "required target-device capability is unavailable: \
             ACACIA_ACCEPTANCE_WINDOWS_DEVICE_ID is not set",
        ),
    ] {
        let CapabilityPreflight::Unavailable(reason) =
            preflight_target_device(target, &mut |_| None)
        else {
            panic!("an unset {target:?} device must be unavailable");
        };
        assert_eq!(reason, expected);
        assert!(!reason.contains("containers/macos"), "{reason}");
    }
}

#[test]
fn gpu_adapter_line_names_the_adapter_backend_driver_and_class() {
    assert_eq!(
        gpu_adapter_line(
            "wgpu",
            "llvmpipe",
            Some("Mesa 26.2.4"),
            DeviceClass::Software
        ),
        "gpu adapter: 'llvmpipe' on wgpu, driver Mesa 26.2.4, class Software"
    );
    for driver in [None, Some("")] {
        assert_eq!(
            gpu_adapter_line("wgpu", "Apple M4", driver, DeviceClass::Integrated),
            "gpu adapter: 'Apple M4' on wgpu, driver unknown, class Integrated"
        );
    }
}
