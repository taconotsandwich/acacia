use acacia_project::manifest::{BuildHostKind, BuildHostProfile};

use super::super::{
    context::OwnedHostSelection, host_config::validate_host_build_config_parts, TargetPlatform,
};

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
    let error = validate_host_build_config_parts(TargetPlatform::Bare, &OwnedHostSelection::Std)
        .unwrap_err();
    assert_eq!(error.to_string(), "bare requires a no-std host profile");
}

#[test]
fn no_std_profile_is_rejected_until_a_shape_exists() {
    let error = validate_host_build_config_parts(
        TargetPlatform::Bare,
        &selected(BuildHostKind::NoStd, None),
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "no no-std host shape exists yet; bare hosts land with the bare staticlib host"
    );
}

#[test]
fn zero_heap_bytes_is_rejected() {
    let error = validate_host_build_config_parts(
        TargetPlatform::Linux,
        &selected(BuildHostKind::Std, Some(0)),
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "[build.host.handheld].heap_bytes must be greater than zero"
    );
}
