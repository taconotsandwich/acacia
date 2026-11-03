//! What the proxy makes of inspection: a request crosses the wire and its answer
//! comes back, and a child that goes away with the request open is itself the
//! answer.

use super::*;
use crate::{InspectionRequest, InspectionUnavailable, PlaySessionId};

fn request(session: PlaySessionId) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: "fixture".to_owned(),
        query: vec![0xff, b'\n'],
    }
}

#[test]
fn a_request_goes_over_the_wire_and_its_answer_comes_back() {
    let (mut backend, peer) = connect(answer_well);

    let session = backend
        .inspection_session()
        .expect("the peer must report a session");
    let snapshot = backend
        .inspect(request(session))
        .expect("the peer must answer with a snapshot");
    assert_eq!(snapshot.session, session);
    assert_eq!(snapshot.domain, "fixture");

    drop(backend);
    assert_eq!(
        peer.conversation(),
        vec!["1 InspectionSession", "2 Inspect fixture", "3 Shutdown"]
    );
}

#[test]
fn a_child_that_exits_with_the_request_open_answers_that_the_session_ended() {
    let mut child = child_command("#!/bin/sh\nread request\nexit 3\n");
    let mut backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT)
        .expect("a stand-in child must spawn");

    let reply = backend.inspect(request(PlaySessionId::fresh()));
    let Err(InspectionUnavailable::SessionEnded { detail }) = reply else {
        panic!("the request must end with the session, got {reply:?}");
    };
    assert!(
        detail.contains("status 3"),
        "the answer must say how the child ended, got {detail}"
    );

    assert_eq!(
        backend.inspection_session(),
        None,
        "a child that is gone has no session"
    );
    let reply = backend.inspect(request(PlaySessionId::fresh()));
    assert!(
        matches!(reply, Err(InspectionUnavailable::SessionEnded { .. })),
        "a later request must get the same answer, got {reply:?}"
    );
}

#[test]
fn a_child_that_never_answers_ends_the_request_at_the_deadline() {
    let mut child = child_command("#!/bin/sh\nread request\nexec sleep 30\n");
    let mut backend = IpcPlayBackend::spawn_command(&mut child, Duration::from_millis(200))
        .expect("a stand-in child must spawn");

    let started = Instant::now();
    let reply = backend.inspect(request(PlaySessionId::fresh()));
    let waited = started.elapsed();

    assert!(
        waited < Duration::from_secs(2),
        "the request must end on the deadline, waited {waited:?}"
    );
    let Err(InspectionUnavailable::SessionEnded { detail }) = reply else {
        panic!("the request must end with the session, got {reply:?}");
    };
    assert!(
        detail.contains("did not answer within 200 ms"),
        "the answer must name the deadline, got {detail}"
    );
}

#[test]
fn an_answer_of_the_wrong_shape_is_no_snapshot() {
    let (mut backend, peer) = connect(answer_with_a_predicate);

    let reply = backend.inspect(request(PlaySessionId::fresh()));
    let Err(InspectionUnavailable::SessionEnded { detail }) = reply else {
        panic!("a wrong answer must not pass for a snapshot, got {reply:?}");
    };
    assert!(
        detail.contains("Flag"),
        "the answer must say what came back, got {detail}"
    );
    assert_eq!(
        backend.inspection_session(),
        None,
        "a wrong answer must not pass for a session"
    );

    drop(backend);
    peer.conversation();
}
