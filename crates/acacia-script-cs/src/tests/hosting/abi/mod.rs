use super::*;

fn error_text(actual: i32, host: ManagedHostKind) -> String {
    match validate_managed_abi(actual, host) {
        Ok(()) => panic!("handshake {actual:#010x} must be rejected by {host:?}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn player_host_accepts_a_bare_version_handshake() {
    assert!(validate_managed_abi(MANAGED_ABI_VERSION, ManagedHostKind::Player).is_ok());
}

#[test]
fn editor_host_accepts_the_editor_capability() {
    assert!(
        validate_managed_abi(
            MANAGED_ABI_VERSION | MANAGED_ABI_EDITOR_CAPABILITY,
            ManagedHostKind::Editor
        )
        .is_ok()
    );
}

#[test]
fn player_host_rejects_an_editor_managed_build() {
    let error = error_text(
        MANAGED_ABI_VERSION | MANAGED_ABI_EDITOR_CAPABILITY,
        ManagedHostKind::Player,
    );
    assert!(error.contains("capability mismatch"), "{error}");
    assert!(error.contains("-p:AcaciaEditor=false"), "{error}");
}

#[test]
fn editor_host_rejects_a_player_managed_build() {
    let error = error_text(MANAGED_ABI_VERSION, ManagedHostKind::Editor);
    assert!(error.contains("capability mismatch"), "{error}");
    assert!(error.contains("-p:AcaciaEditor=true"), "{error}");
}

#[test]
fn unknown_capabilities_are_rejected_before_the_flavor_check() {
    let error = error_text(
        MANAGED_ABI_VERSION | MANAGED_ABI_EDITOR_CAPABILITY | (1 << 17),
        ManagedHostKind::Editor,
    );
    assert!(error.contains("unknown capabilities 0x00030000"), "{error}");
}

#[test]
fn a_wrong_version_is_reported_from_the_version_half() {
    for host in [ManagedHostKind::Editor, ManagedHostKind::Player] {
        let unsupported = MANAGED_ABI_VERSION + 1;
        let error = error_text(unsupported | host.capabilities(), host);
        assert_eq!(
            error,
            format!(
                "managed gameplay assembly load failed: managed ABI version mismatch: \
                 expected {MANAGED_ABI_VERSION}, got {unsupported}"
            )
        );
    }
}
