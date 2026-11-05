use super::*;
#[test]
fn cursor_reports_eviction_filters_without_stalling_and_rejects_other_sessions() {
    let mut events = Events::default();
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
    assert!(
        Events::default()
            .observe(ObserveArguments {
                cursor: page["cursor"].as_str().map(str::to_owned),
                ..Default::default()
            })
            .is_err()
    );
}
