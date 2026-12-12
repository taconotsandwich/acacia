use super::*;

fn report() -> Report {
    Report {
        schema: crate::kani::REPORT_SCHEMA,
        source: "current".into(),
        contract: crate::kani::contract(),
        groups: Vec::new(),
    }
}

#[test]
fn stale_sources_changed_scopes_and_incomplete_groups_are_rejected() {
    assert!(qualify_identity(&report(), "current").is_ok());
    assert!(qualify_identity(&report(), "changed").is_err());
    let mut changed = report();
    changed.contract["default_unwind"] = serde_json::json!(0);
    assert!(qualify_identity(&changed, "current").is_err());
    assert!(qualify_source(report(), "current").is_err());
}
