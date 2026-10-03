use super::*;

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn usage() -> String {
    "usage: acacia-dev probe <gpu-adapter|av1-video-decode-queue|apple-hardware-av1-decoder|\
     audio-output-device|linux-network-isolation|packed-player-host|android-device|ios-device|\
     windows-device|linux-kde-gui|macos-gui>"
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
        args(&["browser-runner"]),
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
        ("android", ANDROID_DEVICE_ID_ENV),
        ("ios", IOS_DEVICE_ID_ENV),
        ("windows", WINDOWS_DEVICE_ID_ENV),
    ] {
        let mut lookups = Vec::new();
        let CapabilityPreflight::Unavailable(reason) =
            preflight_target_device(Some(target), &mut |name| {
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
            preflight_target_device(Some(target), &mut |_| Some(OsString::new())),
            CapabilityPreflight::Failed(format!(
                "target-device capability preflight failed: {variable} is empty"
            ))
        );
        assert_eq!(
            preflight_target_device(Some(target), &mut |_| Some(OsString::from("device-01"))),
            CapabilityPreflight::Ready
        );
    }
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
