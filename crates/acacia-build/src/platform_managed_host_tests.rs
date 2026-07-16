//! Exhaustive matrix coverage for [`resolve_managed_host_mode`]. Split out of
//! `platform.rs` to keep that file under the module size budget.

use super::{
    resolve_managed_host_mode, resolve_requested_runtime, validate_managed_mode_override,
    BuildProfile, ManagedHostMode, ManagedRuntimeRequest, PlatformError, TargetPlatform,
};

const DEVICE_TARGETS: [TargetPlatform; 3] = [
    TargetPlatform::Android,
    TargetPlatform::Ios,
    TargetPlatform::IosSimulator,
];

const DESKTOP_TARGETS: [TargetPlatform; 6] = [
    TargetPlatform::Windows,
    TargetPlatform::Linux,
    TargetPlatform::SteamOS,
    TargetPlatform::Fedora,
    TargetPlatform::Ubuntu,
    TargetPlatform::MacOS,
];

const PROFILES: [BuildProfile; 3] = [BuildProfile::Dev, BuildProfile::Release, BuildProfile::Dist];

const SHIPPING_PROFILES: [BuildProfile; 2] = [BuildProfile::Release, BuildProfile::Dist];

const REQUESTS: [Option<ManagedRuntimeRequest>; 3] = [
    None,
    Some(ManagedRuntimeRequest::CoreClr),
    Some(ManagedRuntimeRequest::NativeAot),
];

/// A host on the same OS family as `target`, so a NativeAOT request is not
/// gated by the cross-OS rule.
fn same_os_host(target: TargetPlatform) -> TargetPlatform {
    match target {
        TargetPlatform::Windows => TargetPlatform::Windows,
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu => TargetPlatform::Linux,
        TargetPlatform::MacOS => TargetPlatform::MacOS,
        other => panic!("no same-OS desktop host for {other:?}"),
    }
}

/// A host on a different OS family from `target`.
fn foreign_os_host(target: TargetPlatform) -> TargetPlatform {
    match target {
        TargetPlatform::MacOS => TargetPlatform::Linux,
        _ => TargetPlatform::MacOS,
    }
}

#[test]
fn runtime_request_parsing_is_case_insensitive() {
    assert_eq!(
        "coreclr".parse::<ManagedRuntimeRequest>().unwrap(),
        ManagedRuntimeRequest::CoreClr
    );
    assert_eq!(
        "CoreCLR".parse::<ManagedRuntimeRequest>().unwrap(),
        ManagedRuntimeRequest::CoreClr
    );
    assert_eq!(
        "nativeaot".parse::<ManagedRuntimeRequest>().unwrap(),
        ManagedRuntimeRequest::NativeAot
    );
    assert_eq!(
        "NativeAOT".parse::<ManagedRuntimeRequest>().unwrap(),
        ManagedRuntimeRequest::NativeAot
    );
    assert_eq!(
        "native-aot".parse::<ManagedRuntimeRequest>().unwrap(),
        ManagedRuntimeRequest::NativeAot
    );
}

#[test]
fn unknown_runtime_request_names_the_offender() {
    let err = "mono".parse::<ManagedRuntimeRequest>().unwrap_err();
    let message = err.to_string();
    match &err {
        PlatformError::UnknownScriptingRuntime(value) => assert_eq!(value, "mono"),
        other => panic!("expected UnknownScriptingRuntime, got {other:?}"),
    }
    assert!(message.contains("mono"));
    assert!(message.contains("coreclr"));
    assert!(message.contains("nativeaot"));
}

#[test]
fn web_target_is_never_routed_through_the_resolver() {
    for profile in PROFILES {
        for requested in REQUESTS {
            for host in [
                TargetPlatform::MacOS,
                TargetPlatform::Linux,
                TargetPlatform::Windows,
            ] {
                let result =
                    resolve_managed_host_mode(TargetPlatform::Web, profile, requested, host);
                assert!(
                    matches!(result, Err(PlatformError::WebHasNoHostMode)),
                    "web/{profile:?}/{requested:?}/{host:?} = {result:?}"
                );
            }
        }
    }
}

#[test]
fn device_targets_are_always_nativeaot() {
    // Device targets short-circuit before profile and request are considered,
    // including cross-OS hosts (Android/iOS legitimately cross-compile).
    for target in DEVICE_TARGETS {
        for profile in PROFILES {
            for requested in REQUESTS {
                for host in [TargetPlatform::MacOS, TargetPlatform::Linux] {
                    let mode = resolve_managed_host_mode(target, profile, requested, host)
                        .expect("device targets always resolve");
                    assert_eq!(
                        mode,
                        ManagedHostMode::NativeAot,
                        "{target:?}/{profile:?}/{requested:?}/{host:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn desktop_dev_is_always_coreclr_regardless_of_request() {
    for target in DESKTOP_TARGETS {
        let host = same_os_host(target);
        for requested in REQUESTS {
            let mode = resolve_managed_host_mode(target, BuildProfile::Dev, requested, host)
                .expect("desktop dev always resolves");
            assert_eq!(
                mode,
                ManagedHostMode::CoreClr,
                "{target:?}/dev/{requested:?}"
            );
        }
        // Even a foreign host stays CoreCLR in dev (CoreCLR cross-builds are
        // allowed) — the NativeAOT cross-OS rule never triggers for dev.
        let mode = resolve_managed_host_mode(
            target,
            BuildProfile::Dev,
            Some(ManagedRuntimeRequest::NativeAot),
            foreign_os_host(target),
        )
        .expect("desktop dev always resolves");
        assert_eq!(mode, ManagedHostMode::CoreClr);
    }
}

#[test]
fn desktop_release_defaults_to_coreclr_when_unset_or_coreclr() {
    for target in DESKTOP_TARGETS {
        for profile in SHIPPING_PROFILES {
            for requested in [None, Some(ManagedRuntimeRequest::CoreClr)] {
                // The default holds no matter the host, including cross-OS
                // CoreCLR shipping builds.
                for host in [same_os_host(target), foreign_os_host(target)] {
                    let mode = resolve_managed_host_mode(target, profile, requested, host)
                        .expect("desktop coreclr always resolves");
                    assert_eq!(
                        mode,
                        ManagedHostMode::CoreClr,
                        "{target:?}/{profile:?}/{requested:?}/{host:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn desktop_release_nativeaot_opt_in_on_matching_host() {
    for target in DESKTOP_TARGETS {
        for profile in SHIPPING_PROFILES {
            let mode = resolve_managed_host_mode(
                target,
                profile,
                Some(ManagedRuntimeRequest::NativeAot),
                same_os_host(target),
            )
            .expect("matching-host AOT resolves");
            assert_eq!(
                mode,
                ManagedHostMode::NativeAot,
                "{target:?}/{profile:?}/nativeaot/same-host"
            );
        }
    }
}

#[test]
fn desktop_release_nativeaot_rejects_foreign_host() {
    for target in DESKTOP_TARGETS {
        for profile in SHIPPING_PROFILES {
            let host = foreign_os_host(target);
            let err = resolve_managed_host_mode(
                target,
                profile,
                Some(ManagedRuntimeRequest::NativeAot),
                host,
            )
            .expect_err("cross-OS AOT must fail fast");
            match err {
                PlatformError::CrossOsNativeAot {
                    host: host_token,
                    target: target_token,
                } => {
                    assert_eq!(host_token, host.package_token());
                    assert_eq!(target_token, target.package_token());
                }
                other => panic!("expected CrossOsNativeAot, got {other:?}"),
            }
        }
    }
}

#[test]
fn linux_family_hosts_are_treated_as_one_os_for_aot() {
    // Building a SteamOS/Fedora/Ubuntu desktop target from a plain Linux host
    // (same OS family) must be allowed for NativeAOT.
    for target in [
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
    ] {
        let mode = resolve_managed_host_mode(
            target,
            BuildProfile::Release,
            Some(ManagedRuntimeRequest::NativeAot),
            TargetPlatform::Ubuntu,
        )
        .expect("linux-family AOT resolves");
        assert_eq!(mode, ManagedHostMode::NativeAot, "{target:?}");
    }
}

const OVERRIDES: [ManagedRuntimeRequest; 2] = [
    ManagedRuntimeRequest::CoreClr,
    ManagedRuntimeRequest::NativeAot,
];

#[test]
fn managed_mode_override_accepted_only_on_desktop_shipping_profiles() {
    // The override is meaningful exactly where the runtime is a real choice:
    // desktop (non-device) release/dist builds. Both values are accepted there.
    for target in DESKTOP_TARGETS {
        for profile in SHIPPING_PROFILES {
            for requested in OVERRIDES {
                assert!(
                    validate_managed_mode_override(target, profile, requested).is_ok(),
                    "{target:?}/{profile:?}/{requested:?} should be accepted"
                );
            }
        }
    }
}

#[test]
fn managed_mode_override_rejected_on_web_and_device_targets() {
    // Web (own managed pipeline) and device targets (unconditional NativeAOT)
    // have a fixed runtime; the override is rejected for BOTH values so the flag
    // is never a silent no-op.
    let fixed_targets = [TargetPlatform::Web]
        .into_iter()
        .chain(DEVICE_TARGETS)
        .collect::<Vec<_>>();
    for target in fixed_targets {
        for profile in PROFILES {
            for requested in OVERRIDES {
                let err = validate_managed_mode_override(target, profile, requested)
                    .expect_err("fixed-runtime target must reject --managed-mode");
                match &err {
                    PlatformError::ManagedModeTargetFixed { target: token } => {
                        assert_eq!(token, target.package_token());
                    }
                    other => panic!("{target:?}/{profile:?}/{requested:?}: expected ManagedModeTargetFixed, got {other:?}"),
                }
                assert!(err.to_string().contains("--managed-mode"));
            }
        }
    }
}

#[test]
fn managed_mode_override_rejected_on_dev_profile_for_both_values() {
    // The dev loop is always CoreCLR; an explicit --managed-mode is rejected for
    // both values on dev, and the message points at release/dist.
    for target in DESKTOP_TARGETS {
        for requested in OVERRIDES {
            let err = validate_managed_mode_override(target, BuildProfile::Dev, requested)
                .expect_err("dev profile must reject --managed-mode");
            match &err {
                PlatformError::ManagedModeDevProfile { requested: echoed } => {
                    assert_eq!(echoed, requested.as_str());
                }
                other => panic!(
                    "{target:?}/{requested:?}: expected ManagedModeDevProfile, got {other:?}"
                ),
            }
            let message = err.to_string();
            assert!(message.contains("release"), "{message}");
            assert!(message.contains("dist"), "{message}");
        }
    }
}

#[test]
fn requested_runtime_prefers_cli_override_over_manifest_both_directions() {
    // CLI coreclr beats manifest nativeaot.
    assert_eq!(
        resolve_requested_runtime(Some(ManagedRuntimeRequest::CoreClr), Some("nativeaot")).unwrap(),
        Some(ManagedRuntimeRequest::CoreClr)
    );
    // CLI nativeaot beats manifest coreclr.
    assert_eq!(
        resolve_requested_runtime(Some(ManagedRuntimeRequest::NativeAot), Some("coreclr")).unwrap(),
        Some(ManagedRuntimeRequest::NativeAot)
    );
    // An override even wins over an otherwise-invalid manifest value: the
    // manifest string is never parsed when the CLI flag is present.
    assert_eq!(
        resolve_requested_runtime(Some(ManagedRuntimeRequest::NativeAot), Some("garbage")).unwrap(),
        Some(ManagedRuntimeRequest::NativeAot)
    );
}

#[test]
fn requested_runtime_falls_back_to_manifest_then_default() {
    // No override: the manifest value is honored.
    assert_eq!(
        resolve_requested_runtime(None, Some("nativeaot")).unwrap(),
        Some(ManagedRuntimeRequest::NativeAot)
    );
    assert_eq!(
        resolve_requested_runtime(None, Some("coreclr")).unwrap(),
        Some(ManagedRuntimeRequest::CoreClr)
    );
    // No override and no manifest value: None, so the resolver applies its own
    // default.
    assert_eq!(resolve_requested_runtime(None, None).unwrap(), None);
    // No override and an unknown manifest value: loud error naming the offender.
    let err = resolve_requested_runtime(None, Some("mono")).unwrap_err();
    match &err {
        PlatformError::UnknownScriptingRuntime(value) => assert_eq!(value, "mono"),
        other => panic!("expected UnknownScriptingRuntime, got {other:?}"),
    }
    assert!(err.to_string().contains("mono"));
}

#[test]
fn managed_runtime_request_as_str_roundtrips() {
    for requested in OVERRIDES {
        assert_eq!(
            requested.as_str().parse::<ManagedRuntimeRequest>().unwrap(),
            requested
        );
    }
    assert_eq!(ManagedRuntimeRequest::CoreClr.as_str(), "coreclr");
    assert_eq!(ManagedRuntimeRequest::NativeAot.as_str(), "nativeaot");
}
