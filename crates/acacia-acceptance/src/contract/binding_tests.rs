use std::collections::BTreeSet;

use super::*;

const ALL_CAPABILITIES: [ScenarioCapability; 8] = [
    ScenarioCapability::Gpu,
    ScenarioCapability::UnixEditorHost,
    ScenarioCapability::NativeFfi,
    ScenarioCapability::Dotnet,
    ScenarioCapability::Nativeaot,
    ScenarioCapability::AndroidToolchain,
    ScenarioCapability::WebToolchain,
    ScenarioCapability::TargetDevice,
];

const CAPABILITY_FREE_ADAPTERS: [ScenarioAdapter; 5] = [
    ScenarioAdapter::RuntimePlay,
    ScenarioAdapter::AssetServer,
    ScenarioAdapter::ImportProcess,
    ScenarioAdapter::CliProcess,
    ScenarioAdapter::Loopback,
];

fn adapter_set(adapters: &[ScenarioAdapter]) -> BTreeSet<ScenarioAdapter> {
    adapters.iter().copied().collect()
}

fn capability_set(capabilities: &[ScenarioCapability]) -> BTreeSet<ScenarioCapability> {
    capabilities.iter().copied().collect()
}

fn binding_violations(
    environment: AcceptanceEnvironment,
    target: Option<PlatformTarget>,
    adapters: &[ScenarioAdapter],
    capabilities: &[ScenarioCapability],
) -> Vec<String> {
    platform_binding_violations(
        environment,
        target,
        &adapter_set(adapters),
        &capability_set(capabilities),
    )
}

fn assert_valid_binding(
    environment: AcceptanceEnvironment,
    target: Option<PlatformTarget>,
    adapters: &[ScenarioAdapter],
    capabilities: &[ScenarioCapability],
) {
    let violations = binding_violations(environment, target, adapters, capabilities);
    assert!(
        violations.is_empty(),
        "expected valid binding for adapters={adapters:?}, capabilities={capabilities:?}, \
         target={target:?}; violations={violations:?}"
    );
}

fn assert_closed_binding_error(
    environment: AcceptanceEnvironment,
    target: Option<PlatformTarget>,
    adapters: &[ScenarioAdapter],
    capabilities: &[ScenarioCapability],
    expected: &str,
) {
    let violations = binding_violations(environment, target, adapters, capabilities);
    assert!(
        violations.iter().any(
            |violation| violation.contains("closed adapter/target binding")
                && violation.contains(expected)
        ),
        "missing closed binding error containing `{expected}` for adapters={adapters:?}, \
         capabilities={capabilities:?}, target={target:?}; violations={violations:?}"
    );
}

#[test]
fn capability_free_adapters_reject_every_capability_as_extra() {
    for adapter in CAPABILITY_FREE_ADAPTERS {
        assert_valid_binding(AcceptanceEnvironment::Headless, None, &[adapter], &[]);
        for capability in ALL_CAPABILITIES {
            assert_closed_binding_error(
                AcceptanceEnvironment::Headless,
                None,
                &[adapter],
                &[capability],
                capability.as_str(),
            );
        }
    }
}

#[test]
fn concrete_boundary_adapters_require_their_exact_capability_sets() {
    let cases: &[(&[ScenarioAdapter], &[ScenarioCapability])] = &[
        (&[ScenarioAdapter::GpuReadback], &[ScenarioCapability::Gpu]),
        (
            &[ScenarioAdapter::EditorSession],
            &[ScenarioCapability::UnixEditorHost],
        ),
        (
            &[ScenarioAdapter::EditorNdjsonProcess],
            &[ScenarioCapability::UnixEditorHost],
        ),
        (
            &[ScenarioAdapter::EditorUi],
            &[ScenarioCapability::UnixEditorHost],
        ),
        (
            &[ScenarioAdapter::ManagedCoreclr],
            &[ScenarioCapability::NativeFfi, ScenarioCapability::Dotnet],
        ),
        (
            &[ScenarioAdapter::ManagedNativeaot],
            &[ScenarioCapability::NativeFfi, ScenarioCapability::Nativeaot],
        ),
    ];
    for (adapters, capabilities) in cases {
        assert_valid_binding(
            AcceptanceEnvironment::Headless,
            None,
            adapters,
            capabilities,
        );
        for missing in *capabilities {
            let incomplete = capabilities
                .iter()
                .copied()
                .filter(|capability| capability != missing)
                .collect::<Vec<_>>();
            assert_closed_binding_error(
                AcceptanceEnvironment::Headless,
                None,
                adapters,
                &incomplete,
                missing.as_str(),
            );
        }
        for extra in ALL_CAPABILITIES {
            if capabilities.contains(&extra) {
                continue;
            }
            let mut excessive = capabilities.to_vec();
            excessive.push(extra);
            assert_closed_binding_error(
                AcceptanceEnvironment::Headless,
                None,
                adapters,
                &excessive,
                extra.as_str(),
            );
        }
    }
}

#[test]
fn platform_build_toolchains_are_exact_for_structural_build_targets() {
    for (target, required) in [
        (
            PlatformTarget::AndroidArm64,
            ScenarioCapability::AndroidToolchain,
        ),
        (PlatformTarget::WebWasm32, ScenarioCapability::WebToolchain),
    ] {
        assert_valid_binding(
            AcceptanceEnvironment::Platform,
            Some(target),
            &[ScenarioAdapter::PlatformBuild],
            &[required],
        );
        assert_closed_binding_error(
            AcceptanceEnvironment::Platform,
            Some(target),
            &[ScenarioAdapter::PlatformBuild],
            &[],
            required.as_str(),
        );
        for extra in ALL_CAPABILITIES {
            if extra == required {
                continue;
            }
            assert_closed_binding_error(
                AcceptanceEnvironment::Platform,
                Some(target),
                &[ScenarioAdapter::PlatformBuild],
                &[required, extra],
                extra.as_str(),
            );
        }
    }
}

#[test]
fn target_device_is_an_authored_platform_launch_distinction() {
    for target in [
        PlatformTarget::Windows,
        PlatformTarget::Ios,
        PlatformTarget::Android,
    ] {
        assert_valid_binding(
            AcceptanceEnvironment::Platform,
            Some(target),
            &[ScenarioAdapter::PlatformBuild],
            &[],
        );
        assert_valid_binding(
            AcceptanceEnvironment::Platform,
            Some(target),
            &[ScenarioAdapter::PlatformBuild],
            &[ScenarioCapability::TargetDevice],
        );
        assert_closed_binding_error(
            AcceptanceEnvironment::Platform,
            Some(target),
            &[ScenarioAdapter::RuntimePlay],
            &[ScenarioCapability::TargetDevice],
            ScenarioCapability::TargetDevice.as_str(),
        );
        for extra in ALL_CAPABILITIES {
            if extra == ScenarioCapability::TargetDevice {
                continue;
            }
            assert_closed_binding_error(
                AcceptanceEnvironment::Platform,
                Some(target),
                &[ScenarioAdapter::PlatformBuild],
                &[extra],
                extra.as_str(),
            );
        }
    }
}

#[test]
fn combined_adapters_require_the_exact_union_without_duplicates() {
    let adapters = [
        ScenarioAdapter::RuntimePlay,
        ScenarioAdapter::EditorSession,
        ScenarioAdapter::GpuReadback,
        ScenarioAdapter::ManagedCoreclr,
        ScenarioAdapter::ManagedNativeaot,
        ScenarioAdapter::PlatformBuild,
    ];
    let required = [
        ScenarioCapability::Gpu,
        ScenarioCapability::UnixEditorHost,
        ScenarioCapability::NativeFfi,
        ScenarioCapability::Dotnet,
        ScenarioCapability::Nativeaot,
        ScenarioCapability::AndroidToolchain,
    ];
    assert_valid_binding(
        AcceptanceEnvironment::Platform,
        Some(PlatformTarget::AndroidArm64),
        &adapters,
        &required,
    );
    for missing in required {
        let incomplete = required
            .iter()
            .copied()
            .filter(|capability| *capability != missing)
            .collect::<Vec<_>>();
        assert_closed_binding_error(
            AcceptanceEnvironment::Platform,
            Some(PlatformTarget::AndroidArm64),
            &adapters,
            &incomplete,
            missing.as_str(),
        );
    }
    let mut excessive = required.to_vec();
    excessive.push(ScenarioCapability::WebToolchain);
    assert_closed_binding_error(
        AcceptanceEnvironment::Platform,
        Some(PlatformTarget::AndroidArm64),
        &adapters,
        &excessive,
        ScenarioCapability::WebToolchain.as_str(),
    );
}

#[test]
fn combined_launch_adapters_allow_only_target_device_beyond_the_required_union() {
    let adapters = [
        ScenarioAdapter::GpuReadback,
        ScenarioAdapter::ManagedCoreclr,
        ScenarioAdapter::PlatformBuild,
    ];
    let required = [
        ScenarioCapability::Gpu,
        ScenarioCapability::NativeFfi,
        ScenarioCapability::Dotnet,
    ];
    assert_valid_binding(
        AcceptanceEnvironment::Platform,
        Some(PlatformTarget::Windows),
        &adapters,
        &required,
    );
    let mut launch = required.to_vec();
    launch.push(ScenarioCapability::TargetDevice);
    assert_valid_binding(
        AcceptanceEnvironment::Platform,
        Some(PlatformTarget::Windows),
        &adapters,
        &launch,
    );
    launch.push(ScenarioCapability::Nativeaot);
    assert_closed_binding_error(
        AcceptanceEnvironment::Platform,
        Some(PlatformTarget::Windows),
        &adapters,
        &launch,
        ScenarioCapability::Nativeaot.as_str(),
    );
}
