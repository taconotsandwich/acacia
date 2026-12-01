use super::console_level_rank;

#[test]
fn console_level_rank_accepts_only_canonical_levels() {
    assert_eq!(console_level_rank("Info"), Some(1));
    assert_eq!(console_level_rank("Warn"), Some(2));
    assert_eq!(console_level_rank("Error"), Some(3));
    assert_eq!(console_level_rank("Unknown"), None);
}

#[test]
fn job_value_includes_timing_fields() {
    let encoded = super::job_value(super::EditorJobSnapshot {
        id: crate::session::EditorJobId::from_u64(7),
        kind: crate::session::EditorJobKind::ImportAssets,
        label: "Import".into(),
        status: crate::session::EditorJobStatus::Succeeded,
        progress_percent: 100,
        message: "Done".into(),
        error_kind: None,
        result: None,
        queued_at_ms: 1_000,
        started_at_ms: Some(1_010),
        duration_ms: Some(15.5),
    });
    let json = serde_json::to_value(encoded).unwrap();
    assert_eq!(json["queuedAtMs"], 1_000);
    assert_eq!(json["startedAtMs"], 1_010);
    assert_eq!(json["durationMs"], 15.5);
}
