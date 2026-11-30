//! Inspection across a real process boundary, using the same served fixture
//! as the prepared deadline benchmark.

use std::fs::File;
use std::os::fd::FromRawFd;

use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node};
use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_editor_play::{
    GraphRevision, InspectionIdentity, InspectionRequest, InspectionUnavailable, PlayModeBackend,
};

use crate as runtime_api;
#[expect(
    dead_code,
    reason = "the shared inspection fixture also prepares benchmark executables"
)]
#[path = "../../examples/support/inspection.rs"]
mod fixture;
use fixture::*;

/// The served side, run in the process [`fixture_child`] starts.
#[test]
#[ignore = "subprocess helper"]
fn fixture_play_child() {
    if std::env::var_os(CHILD_VAR).is_none() {
        return;
    }
    // SAFETY: the script that started this process opened this descriptor for
    // it, and nothing else here names it, so the file is its only owner.
    let wire = unsafe { File::from_raw_fd(WIRE_FD) };
    fixture::serve_child(wire);
}

#[test]
fn a_snapshot_comes_from_the_other_process_with_all_four_identities() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, session) = entered(&project);
    let stepped = backend.step(2).expect("the session must step");

    let snapshot = backend
        .inspect(asking_for_the_root(session))
        .expect("the fixture must answer");

    assert_eq!(snapshot.session, session);
    assert_eq!(snapshot.domain, DOMAIN);
    assert_eq!(snapshot.frame, stepped.frame);
    assert_eq!(snapshot.records.len(), 1);
    assert_eq!(
        snapshot.records[0].identity,
        InspectionIdentity {
            entity: minimal_node().id,
            graph_revision: Some(GraphRevision {
                graph: GRAPH,
                revision: REVISION,
            }),
            execution: Some(1),
            source_node: Some(SOURCE_NODE),
        }
    );
    let capture = read_payload(&snapshot.records[0]);
    assert_eq!(Some(capture.process), backend.child_id());
    assert_ne!(
        capture.process,
        std::process::id(),
        "the answer must have crossed a process boundary"
    );
}

#[test]
fn a_request_for_an_earlier_session_is_refused_before_it_reaches_the_provider() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, earlier) = entered(&project);
    backend.exit().expect("the session must end");

    assert_eq!(backend.inspection_session(), None);
    assert_eq!(
        backend.inspect(asking_for_the_root(earlier)),
        Err(InspectionUnavailable::NoSession)
    );

    backend
        .enter(&minimal_world(), project.path())
        .expect("the child must enter the world again");
    let running = backend
        .inspection_session()
        .expect("the child must report the new session");
    assert_ne!(running, earlier);
    assert_eq!(
        backend.inspect(asking_for_the_root(earlier)),
        Err(InspectionUnavailable::StaleSession {
            requested: earlier,
            answered_by: running,
        })
    );

    let snapshot = backend
        .inspect(asking_for_the_root(running))
        .expect("the running session must answer");
    assert_eq!(snapshot.session, running);
    assert_eq!(
        read_payload(&snapshot.records[0]).count,
        1,
        "the stale requests must not have reached the provider"
    );
}

#[test]
fn a_session_that_ends_with_the_request_open_answers_that_it_ended() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, session) = entered(&project);

    let reply = backend.inspect(asking(session, QUERY_EXIT));
    let Err(InspectionUnavailable::SessionEnded { detail }) = reply else {
        panic!("the request must end with the session, got {reply:?}");
    };
    assert!(
        detail.contains(&format!("status {EXIT_STATUS}")),
        "the answer must say how the process ended, got {detail}"
    );

    assert_eq!(backend.inspection_session(), None);
    let reply = backend.inspect(asking_for_the_root(session));
    assert!(
        matches!(reply, Err(InspectionUnavailable::SessionEnded { .. })),
        "a later request must get the same answer, got {reply:?}"
    );
}

#[test]
fn a_session_that_stops_answering_cannot_hold_a_request_past_its_deadline() {
    let project = tempfile::tempdir().expect("a project directory");
    let (backend, session) = entered(&project);
    fixture::deadline(backend, session, false);
}

#[test]
fn a_domain_that_cannot_answer_says_why_and_the_session_carries_on() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, session) = entered(&project);

    assert_eq!(
        backend.inspect(InspectionRequest {
            session,
            domain: "nobody".to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::UnknownDomain {
            domain: "nobody".to_owned(),
        })
    );
    assert_eq!(
        backend.inspect(asking(session, QUERY_REFUSE)),
        Err(InspectionUnavailable::ProviderFailed {
            domain: DOMAIN.to_owned(),
            detail: "the fixture refuses".to_owned(),
        })
    );

    assert_eq!(backend.inspection_session(), Some(session));
    backend
        .inspect(asking_for_the_root(session))
        .expect("the session must still answer");
}

/// The editor's own entry points over the same process: nothing here touches a
/// world, because the world is not in this process.
#[test]
fn the_editor_inspects_a_session_running_in_another_process() {
    crate::entry::initialize_editor_registry();
    let project = tempfile::tempdir().expect("a project directory");
    let world = minimal_world();
    let mut state = EditorState::default();
    state.set_project(
        "Inspected",
        project.path().to_str().expect("a utf-8 project path"),
        "Ready",
    );
    state.set_world_document("assets/worlds/main.acacia", &world.header);
    state.set_nodes(vec![Node::from_node_data(minimal_node())]);
    let child = fixture_child(&project);
    let process = child.child_id();
    let mut session = EditorSession::from_state(state);
    session
        .install_play_backend(child)
        .expect("the fixture child must install");

    assert_eq!(session.play_inspection_session(), None);
    assert!(
        session
            .enter_play_mode()
            .expect("the session must enter")
            .is_success()
    );
    let running = session
        .play_inspection_session()
        .expect("Play must report its session");

    let snapshot = session
        .inspect_play(asking_for_the_root(running))
        .expect("the running session must answer");
    assert_eq!(snapshot.session, running);
    assert_eq!(snapshot.records[0].identity.entity, minimal_node().id);
    assert_eq!(Some(read_payload(&snapshot.records[0]).process), process);

    session.exit_play_mode().expect("the session must exit");
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking_for_the_root(running)),
        Err(InspectionUnavailable::NoSession)
    );
}
