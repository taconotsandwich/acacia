use super::window_updates::window_state;
use super::*;

#[test]
fn an_idle_tick_builds_only_the_snapshot_its_own_check_compares() {
    let mut state = window_state();
    let services = state.services().unwrap().clone();
    let snapshots = services.session().borrow().snapshot_handle();
    let start = Instant::now();
    let mut step = |millis| {
        let published = snapshots.read().snapshot;
        let _host = state.managed_scope();
        state.tick_at(&published, start + Duration::from_millis(millis));
        state.deliver_editor_events();
    };
    // The first ticks do what a session that just opened leaves to do.
    step(0);
    step(1);
    let version = snapshots.version();
    let builds = EditorSession::snapshot_builds();

    step(2);

    assert_eq!(snapshots.version(), version, "the tick had nothing to publish");
    assert_eq!(
        EditorSession::snapshot_builds(),
        builds + 1,
        "telling the events what changed builds no snapshot"
    );
}

#[test]
fn delivering_events_twice_after_one_publish_compares_it_once() {
    let state = window_state();
    let services = state.services().unwrap().clone();
    let _host = state.managed_scope();
    services
        .session()
        .borrow_mut()
        .push_console_entry(acacia_editor::state::ConsoleEntry::warn("told once", "frames"));
    services.session().borrow().publish_snapshot();
    let told = || {
        let page = services
            .agentic_board
            .jobs
            .events()
            .observe(acacia_editor_protocol::agentic::ObserveArguments {
                topic: Some("console.changed".into()),
                limit: Some(16),
                ..Default::default()
            })
            .unwrap();
        page["events"].as_array().unwrap().len()
    };

    state.deliver_editor_events();
    assert_eq!(told(), 1, "the published entry is told");
    let builds = EditorSession::snapshot_builds();
    state.deliver_editor_events();

    assert_eq!(told(), 1);
    assert_eq!(EditorSession::snapshot_builds(), builds);
}
