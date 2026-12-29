use super::*;
use acacia_editor::state::EditorState;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::api};

fn console_entries(services: &EditorServices) -> EditorHostResponse {
    services.dispatch(
        &acacia_editor::host::EditorHost::new(),
        crate::render_coordinator::tick::EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        &EditorHostRequest::new(api::EDITOR_SESSION_CONSOLE_GET_ENTRIES),
    )
}

#[test]
fn a_query_route_shows_the_viewport_a_selection_made_on_the_session() {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    let services = services_of(EditorSession::from_state(state));
    let node = services.session().borrow().snapshot().nodes.last().unwrap().id.clone();
    services.session().borrow_mut().select_nodes(&[]);
    assert!(console_entries(&services).is_success());
    assert!(services.render().viewport_selection().is_empty());

    services
        .session()
        .borrow_mut()
        .select_nodes(std::slice::from_ref(&node));
    assert!(console_entries(&services).is_success());

    assert_eq!(services.render().viewport_selection(), [node]);
    services.shutdown();
}

#[test]
fn a_query_route_publishes_a_log_line_that_arrived_before_it() {
    let (logs, receiver) = acacia_console::LogCollector::channel();
    let services = services_with(EditorSession::from_state(EditorState::default()), receiver);
    assert!(console_entries(&services).is_success());

    logs.send(acacia_console::LogEntry {
        id: 1,
        timestamp_ms: 0.0,
        frame_number: None,
        level: acacia_console::LogLevel::Warning,
        category: "routes".into(),
        message: "arrived before a query".into(),
        source: acacia_console::LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    });
    assert!(console_entries(&services).is_success());

    let published = services.published().snapshot;
    assert!(
        published
            .console_entries
            .iter()
            .any(|entry| entry.message == "arrived before a query")
    );
    services.shutdown();
}

#[test]
fn a_query_route_builds_the_snapshot_it_is_answered_from_and_no_other() {
    let services = services();
    assert!(console_entries(&services).is_success());
    let version = services.published().version;
    let builds = EditorSession::snapshot_builds();

    assert!(console_entries(&services).is_success());

    assert_eq!(services.published().version, version + 1);
    // A test build also compares the session with what the query published.
    assert_eq!(EditorSession::snapshot_builds(), builds + 2);
    services.shutdown();
}
