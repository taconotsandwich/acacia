use super::*;

#[test]
fn priority_share_equal_priorities_returns_half() {
    assert!((priority_share(50, 50) - 0.5).abs() < 1e-6);
    assert!((priority_share(99, 99) - 0.5).abs() < 1e-6);
}

#[test]
fn priority_share_high_importance_self_gets_permissive_plane() {
    // Spec §7: priority 0 = "barely adjusts its velocity"; priority 99
    // = adjusts the most. The ORCA half-plane is more permissive when
    // `share` is high (the plane offset is pushed further along the
    // avoidance direction). With `share = priority_other / (sum)`, the
    // share is high when self priority is low (high importance).
    let s = priority_share(0, 99);
    assert!(
        s > 0.95,
        "priority-0 self should have permissive plane; got {s}"
    );

    let s = priority_share(99, 0);
    assert!(
        s < 0.05,
        "priority-99 self should have restrictive plane; got {s}"
    );
}
