
use acacia_acceptance::COMPLETE_ACCEPTANCE_CATALOG_MARKER;

use super::require_exact_catalog_marker;

#[test]
fn catalog_marker_prefix_is_not_a_per_partition_marker() {
    assert_ne!(
        COMPLETE_ACCEPTANCE_CATALOG_MARKER,
        acacia_acceptance::FINAL_MARKER
    );
}

#[test]
fn exact_complete_catalog_marker_is_required_once() {
    let marker = format!(
            "{COMPLETE_ACCEPTANCE_CATALOG_MARKER} selected=2 passed=1 failed=1 unavailable=0 skipped=0 disputed=0 run_failures=0 targets=2"
        );
    assert!(require_exact_catalog_marker(&format!("setup\n{marker}\n"), &marker).is_ok());
    for output in [
        String::new(),
        format!("{marker} changed\n"),
        format!(" {marker}\n"),
        format!("{marker}\n{marker}\n"),
    ] {
        assert!(require_exact_catalog_marker(&output, &marker).is_err());
    }
}
