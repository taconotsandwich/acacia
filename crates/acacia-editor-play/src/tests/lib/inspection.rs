//! The inspection types on the wire, and what a backend answers when it has no
//! session to inspect.

use uuid::Uuid;

use super::DefaultOnlyBackend;
use crate::ipc::{Request, RequestEnvelope, Response, ResponseEnvelope, decode, encode};
use crate::{
    GraphRevision, InspectionIdentity, InspectionRecord, InspectionRequest, InspectionSnapshot,
    InspectionUnavailable, PlayModeBackend, PlaySessionId,
};

/// Bytes a text format could not carry, and the byte that ends a frame.
const OPAQUE: [u8; 3] = [0xff, b'\n', 0x00];

fn request(session: PlaySessionId) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: "fixture".to_owned(),
        query: OPAQUE.to_vec(),
    }
}

fn snapshot(session: PlaySessionId) -> InspectionSnapshot {
    InspectionSnapshot {
        session,
        domain: "fixture".to_owned(),
        frame: 12,
        records: vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: Uuid::from_u128(1),
                graph_revision: Some(GraphRevision {
                    graph: Uuid::from_u128(2),
                    revision: 3,
                }),
                execution: Some(4),
                source_node: Some(Uuid::from_u128(5)),
            },
            payload: OPAQUE.to_vec(),
        }],
    }
}

fn round_trip_request(request: Request) -> Request {
    let frame = encode(&RequestEnvelope::call(1, request)).expect("a request must encode");
    assert_eq!(frame.matches('\n').count(), 1, "one line, got {frame:?}");
    let decoded: RequestEnvelope = decode(&frame).expect("a request frame must decode");
    decoded.request
}

fn round_trip_response(response: Response) -> Response {
    let frame = encode(&ResponseEnvelope::to(1, response)).expect("a response must encode");
    assert_eq!(frame.matches('\n').count(), 1, "one line, got {frame:?}");
    let decoded: ResponseEnvelope = decode(&frame).expect("a response frame must decode");
    decoded.response
}

#[test]
fn a_request_crosses_the_wire_with_its_query_intact() {
    let session = PlaySessionId::fresh();

    let decoded = round_trip_request(Request::Inspect {
        request: request(session),
    });
    let Request::Inspect { request: decoded } = decoded else {
        panic!("an inspection request must stay one, got {decoded:?}");
    };
    assert_eq!(decoded, request(session));

    let decoded = round_trip_request(Request::InspectionSession);
    assert!(
        matches!(decoded, Request::InspectionSession),
        "asking for the session must stay that, got {decoded:?}"
    );
}

#[test]
fn a_snapshot_crosses_the_wire_with_every_identity_and_its_payload_intact() {
    let session = PlaySessionId::fresh();

    let decoded = round_trip_response(Response::Inspection(Ok(snapshot(session))));
    let Response::Inspection(reply) = decoded else {
        panic!("an inspection answer must stay one, got {decoded:?}");
    };
    assert_eq!(reply, Ok(snapshot(session)));

    let decoded = round_trip_response(Response::InspectionSession(Some(session)));
    let Response::InspectionSession(reported) = decoded else {
        panic!("a session answer must stay one, got {decoded:?}");
    };
    assert_eq!(reported, Some(session));
}

#[test]
fn every_reason_for_no_snapshot_crosses_the_wire() {
    let reasons = [
        InspectionUnavailable::Unsupported,
        InspectionUnavailable::NoSession,
        InspectionUnavailable::StaleSession {
            requested: PlaySessionId::fresh(),
            answered_by: PlaySessionId::fresh(),
        },
        InspectionUnavailable::SessionEnded {
            detail: "the process exited".to_owned(),
        },
        InspectionUnavailable::UnknownDomain {
            domain: "fixture".to_owned(),
        },
        InspectionUnavailable::ProviderFailed {
            domain: "fixture".to_owned(),
            detail: "refused".to_owned(),
        },
    ];
    for reason in reasons {
        let decoded = round_trip_response(Response::Inspection(Err(reason.clone())));
        let Response::Inspection(reply) = decoded else {
            panic!("an inspection answer must stay one, got {decoded:?}");
        };
        assert_eq!(reply, Err(reason));
    }
}

#[test]
fn a_snapshot_stands_only_for_the_session_it_came_from() {
    let captured_in = PlaySessionId::fresh();
    let running = PlaySessionId::fresh();

    assert_eq!(
        snapshot(captured_in).scoped_to(captured_in),
        Ok(snapshot(captured_in))
    );
    assert_eq!(
        snapshot(captured_in).scoped_to(running),
        Err(InspectionUnavailable::StaleSession {
            requested: running,
            answered_by: captured_in,
        })
    );
}

#[test]
fn a_backend_that_adds_nothing_cannot_be_inspected() {
    let mut backend = DefaultOnlyBackend;

    assert_eq!(backend.inspection_session(), None);
    assert_eq!(
        backend.inspect(request(PlaySessionId::fresh())),
        Err(InspectionUnavailable::Unsupported)
    );
}

#[test]
fn a_command_round_trips_on_the_wire_with_its_bytes_intact() {
    let session = PlaySessionId::fresh();

    let decoded = round_trip_request(Request::InspectionCommand {
        request: request(session),
    });

    let Request::InspectionCommand { request: decoded } = decoded else {
        panic!("a command must stay one, got {decoded:?}");
    };
    assert_eq!(decoded, request(session));
}

#[test]
fn a_backend_that_takes_no_commands_says_so() {
    let mut backend = DefaultOnlyBackend;

    assert_eq!(
        backend.inspection_command(request(PlaySessionId::fresh())),
        Err(InspectionUnavailable::Unsupported)
    );
}
