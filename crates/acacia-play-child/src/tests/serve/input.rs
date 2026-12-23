//! The service loop stays alive through input it cannot read: every line
//! is answered, and only readable frames reach the backend.

use std::io::Cursor;

use acacia_asset::RuntimeRole;
use acacia_editor_play::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};

use super::drive_lines;
use crate::serve;
use crate::tests::RecordingBackend;

#[test]
fn a_line_that_is_not_a_request_is_answered_and_the_loop_keeps_serving() {
    let mut backend = RecordingBackend::default();

    let valid = ipc::encode(&RequestEnvelope::call(7, Request::Step { frames: 2 })).expect("a request must encode");
    let input = format!("not json\n\n{{\"id\":1}}\n{valid}");

    let envelopes = drive_lines(&input, &mut backend);

    assert_eq!(envelopes.len(), 4, "every line must be answered");
    for envelope in &envelopes[..3] {
        assert!(
            envelope.id.is_none(),
            "an unreadable frame carries no id to echo, got {:?}",
            envelope.id
        );
        match &envelope.response {
            Response::Invalid(message) => assert!(
                !message.is_empty(),
                "an unreadable frame must be answered with a reason"
            ),
            other => panic!("expected an invalid-frame answer, got {other:?}"),
        }
    }
    assert_eq!(envelopes[3].id, Some(7));
    match &envelopes[3].response {
        Response::Step(Ok(result)) => assert_eq!(result.frame, 20),
        other => panic!("expected the step after the bad lines, got {other:?}"),
    }
    assert_eq!(
        backend.calls,
        ["step(2)"],
        "only the readable frame may reach the backend"
    );
}

#[test]
fn bytes_that_are_not_text_are_answered_and_the_loop_keeps_serving() {
    let mut backend = RecordingBackend::default();
    let valid = ipc::encode(&RequestEnvelope::call(5, Request::IsActive)).expect("a request must encode");

    let mut input = b"\xff\xfe\n".to_vec();
    input.extend_from_slice(valid.as_bytes());
    let mut output = Vec::new();
    serve::run(Cursor::new(input), &mut output, &mut backend, RuntimeRole::Client, None)
        .expect("bytes that are not text must not end the session");

    let output = String::from_utf8(output).expect("the loop must write utf-8 frames");
    let envelopes: Vec<ResponseEnvelope> = output
        .lines()
        .map(|line| ipc::decode(line).expect("every answer must decode"))
        .collect();
    assert_eq!(envelopes.len(), 2, "both lines must be answered");
    assert!(envelopes[0].id.is_none());
    assert!(matches!(envelopes[0].response, Response::Invalid(_)));
    assert_eq!(envelopes[1].id, Some(5));
    assert!(matches!(envelopes[1].response, Response::Flag(false)));
}

#[test]
fn end_of_input_ends_the_loop_without_an_answer() {
    let mut backend = RecordingBackend::default();

    assert!(drive_lines("", &mut backend).is_empty());
    assert!(backend.calls.is_empty());
}

#[test]
fn a_final_frame_without_its_newline_is_still_served() {
    let mut backend = RecordingBackend::default();

    let frame = ipc::encode(&RequestEnvelope::call(3, Request::Step { frames: 1 })).expect("a request must encode");

    let envelopes = drive_lines(frame.trim_end(), &mut backend);

    assert_eq!(envelopes.len(), 1);
    assert_eq!(envelopes[0].id, Some(3));
    assert_eq!(backend.calls, ["step(1)"]);
}
