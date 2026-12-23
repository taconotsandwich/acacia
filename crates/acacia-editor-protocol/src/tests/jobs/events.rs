use super::*;

#[test]
fn cursor_reports_eviction_filters_without_stalling_and_rejects_other_sessions() {
    let mut events = EventLog::default();
    let cursor = events.observe(ObserveArguments::default()).unwrap()["cursor"]
        .as_str()
        .unwrap()
        .to_string();
    for i in 0..140 {
        events.push("jobs.changed", json!(i));
    }
    let page = events
        .observe(ObserveArguments {
            cursor: Some(cursor),
            topic: Some("console.changed".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page["gap"], true);
    assert_eq!(page["hasMore"], false);
    assert_eq!(page["events"], json!([]));
    let elsewhere = EventLog::default().observe(ObserveArguments {
        cursor: page["cursor"].as_str().map(str::to_owned),
        ..Default::default()
    });
    assert_eq!(elsewhere.unwrap_err().code, "session_changed");
}
