use super::*;
use serde_json::Value;

#[test]
fn command_status_distinguishes_completion_from_measurement_inconclusiveness() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("private/status.json");
    let destination = Destination::new(path.clone(), "current-command-token".into()).unwrap();
    for (result, expected) in [
        (Ok(false), "completed"),
        (Ok(true), "inconclusive"),
        (Err("conclusive regression".into()), "failed"),
    ] {
        destination.record("compare", &result).unwrap();
        let marker: Value = storage::read(&path).unwrap();
        assert_eq!(
            marker,
            serde_json::json!({
                "schema": COMMAND_STATUS_SCHEMA, "tool": "acacia-bench", "action": "compare",
                "token": "current-command-token", "status": expected,
            })
        );
    }
}

#[test]
fn a_new_command_records_its_own_token() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("status.json");
    Destination::new(path.clone(), "previous-command".into())
        .unwrap()
        .record("run", &Ok(true))
        .unwrap();
    Destination::new(path.clone(), "current-command".into())
        .unwrap()
        .record("compare", &Ok(false))
        .unwrap();
    let marker: Value = storage::read(&path).unwrap();
    assert_eq!(marker["token"], "current-command");
    assert_eq!(marker["status"], "completed");
}

#[test]
fn status_requires_an_absolute_destination_and_a_bounded_nonempty_token() {
    let directory = tempfile::tempdir().unwrap();
    assert!(Destination::new(PathBuf::from("status.json"), "token".into()).is_err());
    for token in [String::new(), " \n".into(), "x".repeat(129)] {
        assert!(Destination::new(directory.path().join("status.json"), token).is_err());
    }
}
