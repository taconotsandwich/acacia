#[test]
fn requested_roots_for_returns_a_direct_request() {
    let resolved = resolve_engine_packages(["acacia-rendering"]).unwrap();

    assert_eq!(
        resolved.requested_roots_for("acacia-rendering"),
        ["acacia-rendering"]
    );
}

#[test]
fn requested_roots_for_returns_a_transitive_enabler() {
    let resolved = resolve_engine_packages(["acacia-rendering2d"]).unwrap();

    assert_eq!(
        resolved.requested_roots_for("acacia-rendering"),
        ["acacia-rendering2d"]
    );
}

#[test]
fn requested_roots_for_preserves_shared_dependency_root_order() {
    let resolved =
        resolve_engine_packages(["acacia-rendering3d", "acacia-rendering2d"]).unwrap();

    assert_eq!(
        resolved.requested_roots_for("acacia-rendering"),
        ["acacia-rendering3d", "acacia-rendering2d"]
    );
}

#[test]
fn requested_roots_for_returns_empty_when_no_root_enables_the_package() {
    let resolved = resolve_engine_packages(["acacia-rendering2d"]).unwrap();

    assert!(resolved.requested_roots_for("acacia-audio").is_empty());
    assert!(resolved.requested_roots_for("does-not-exist").is_empty());
}
