use acacia_asset::RuntimeRole;
use acacia_project::manifest::{BuildHostKind, BuildHostProfile};

use super::super::{TargetPlatform, context::OwnedHostSelection, host_config::validate_host_build_config_parts};

fn selected(kind: BuildHostKind, heap_bytes: Option<u64>) -> OwnedHostSelection {
    OwnedHostSelection::Profile(
        "handheld".to_string(),
        BuildHostProfile {
            kind,
            target: Some("aarch64-unknown-none".to_string()),
            heap_bytes,
        },
    )
}

#[test]
fn bare_requires_a_no_std_profile() {
    let error = validate_host_build_config_parts(
        TargetPlatform::Bare,
        &OwnedHostSelection::Std,
        RuntimeRole::Client,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(error, crate::error::BuildError::BareRequiresNoStdProfile),
        "unexpected error: {error:?}"
    );
}

#[test]
fn no_std_is_limited_to_desktop_and_bare_targets() {
    validate_host_build_config_parts(
        TargetPlatform::Linux,
        &selected(BuildHostKind::NoStd, None),
        RuntimeRole::Client,
        false,
    )
    .unwrap();
    validate_host_build_config_parts(
        TargetPlatform::MacOS,
        &selected(BuildHostKind::NoStd, None),
        RuntimeRole::Client,
        false,
    )
    .unwrap();
    let error = validate_host_build_config_parts(
        TargetPlatform::Windows,
        &selected(BuildHostKind::NoStd, None),
        RuntimeRole::Client,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            crate::error::BuildError::NoStdTargetRequiresStd {
                ref profile,
                ref target,
            } if profile == "handheld" && target == "windows"
        ),
        "unexpected error: {error:?}"
    );

    validate_host_build_config_parts(
        TargetPlatform::Bare,
        &selected(BuildHostKind::NoStd, None),
        RuntimeRole::Client,
        false,
    )
    .unwrap();
}

#[test]
fn no_std_rejects_server_builds() {
    let error = validate_host_build_config_parts(
        TargetPlatform::Linux,
        &selected(BuildHostKind::NoStd, None),
        RuntimeRole::Server,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(error, crate::error::BuildError::NoStdServer),
        "unexpected error: {error:?}"
    );
}

#[test]
fn no_std_rejects_managed_mode_override() {
    let error = validate_host_build_config_parts(
        TargetPlatform::Linux,
        &selected(BuildHostKind::NoStd, None),
        RuntimeRole::Client,
        true,
    )
    .unwrap_err();
    assert!(
        matches!(error, crate::error::BuildError::NoStdManagedMode),
        "unexpected error: {error:?}"
    );
}

#[test]
fn zero_heap_bytes_is_rejected() {
    let error = validate_host_build_config_parts(
        TargetPlatform::Linux,
        &selected(BuildHostKind::NoStd, Some(0)),
        RuntimeRole::Client,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            crate::error::BuildError::ZeroHostHeap { ref profile } if profile == "handheld"
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn std_heap_bytes_does_not_trip_the_build_validation() {
    validate_host_build_config_parts(
        TargetPlatform::Linux,
        &selected(BuildHostKind::Std, Some(0)),
        RuntimeRole::Client,
        false,
    )
    .unwrap();
}
