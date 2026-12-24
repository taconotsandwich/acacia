//! What the proxy makes of inspection: a request crosses the wire and its answer
//! comes back, and a child that goes away with the request open is itself the
//! answer.

use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};

use super::*;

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

    let session = backend.inspection_session().expect("the peer must report a session");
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
fn the_child_is_asked_for_its_session_once_each_time_it_enters_play() {
    let (mut backend, peer) = connect(answer_well);
    let ask = |backend: &IpcPlayBackend| backend.inspection_session().expect("the peer must report a session");

    let first = ask(&backend);
    assert_eq!(ask(&backend), first, "the game goes on");
    backend.exit().expect("the peer must leave Play");
    assert_ne!(ask(&backend), first, "a game that ended names no later one");

    drop(backend);
    assert_eq!(
        peer.conversation(),
        vec!["1 InspectionSession", "2 Exit", "3 InspectionSession", "4 Shutdown"]
    );
}

#[test]
fn a_child_that_exits_with_the_request_open_answers_that_the_session_ended() {
    let mut child = child_command("#!/bin/sh\nread request\nexit 3\n");
    let mut backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT).expect("a stand-in child must spawn");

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
    crate::ipc_backend::workloads::check(crate::ipc_backend::workloads::Case::InspectionDeadline);
}

#[test]
fn a_child_with_no_answer_to_give_fails_the_request_and_keeps_its_session() {
    fn answer_too_large(id: u64, request: &Request) -> Option<ResponseEnvelope> {
        match request {
            Request::Inspect { .. } | Request::InspectionCommand { .. } => Some(ResponseEnvelope {
                id: Some(id),
                response: Response::Invalid("too large".to_owned()),
            }),
            _ => answer_well(id, request),
        }
    }
    let (mut backend, peer) = connect(answer_too_large);
    let session = PlaySessionId::fresh();

    for reply in [
        backend.inspect(request(session)),
        backend.inspection_command(request(session)),
    ] {
        assert_eq!(
            reply,
            Err(InspectionUnavailable::ProviderFailed {
                domain: "fixture".to_owned(),
                detail: "the play child has no answer to give: too large".to_owned(),
            })
        );
    }

    assert!(backend.inspection_session().is_some(), "the game must go on");
    drop(backend);
    assert_eq!(peer.conversation().len(), 4);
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
