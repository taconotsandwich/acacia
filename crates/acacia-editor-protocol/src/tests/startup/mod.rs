use super::*;

#[test]
fn verdict_round_trip_preserves_one_line_and_failure_reason() {
    let failed = StartupStatus::Failed("bad project\n invalid world\tname".into());
    let line = failed.to_line();
    assert!(!line.contains('\n'));
    assert_eq!(
        StartupStatus::from_line(&line),
        Some(StartupStatus::Failed(
            "bad project invalid world name".into()
        ))
    );
    assert_eq!(
        StartupStatus::from_line(&StartupStatus::Ready.to_line()),
        Some(StartupStatus::Ready)
    );
    assert_eq!(StartupStatus::from_line("ACACIA_EDITOR_READYNESS ok"), None);
    assert_eq!(
        StartupStatus::from_line("ACACIA_EDITOR_READY ok unexpected"),
        None
    );
}

#[test]
fn recovery_window_does_not_overwrite_failed_project_verdict() {
    let mut report = StartupReport::default();
    assert!(
        report
            .record(StartupStatus::Failed("missing world".into()))
            .is_some()
    );
    assert!(report.record(StartupStatus::Ready).is_none());
}
