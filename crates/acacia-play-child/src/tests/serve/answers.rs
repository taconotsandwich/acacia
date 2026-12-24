//! An answer longer than one line may be is refused in its place, and the loop
//! goes on.

use std::io::Cursor;

use acacia_asset::RuntimeRole;
use acacia_editor_play::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};
use acacia_process_supervisor::MAX_LINE_FRAME_BYTES;

use crate::serve;
use crate::tests::RecordingBackend;

/// The lines a game writes that is asked for an answer with `letters` letters
/// in it and then for a step.
fn lines_for(letters: usize) -> Vec<String> {
    let inspect = Request::Inspect {
        request: InspectionRequest {
            session: PlaySessionId::fresh(),
            domain: "fixture".to_owned(),
            query: Vec::new(),
        },
    };
    let input: String = [
        RequestEnvelope::call(1, inspect),
        RequestEnvelope::call(2, Request::Step { frames: 1 }),
    ]
    .iter()
    .map(|envelope| ipc::encode(envelope).expect("a request must encode"))
    .collect();
    let mut backend = RecordingBackend {
        refusal: "x".repeat(letters),
        ..RecordingBackend::default()
    };
    let mut output = Vec::new();
    serve::run(
        Cursor::new(input.into_bytes()),
        &mut output,
        &mut backend,
        RuntimeRole::Client,
        None,
    )
    .expect("the service loop must not fail on in-memory pipes");
    let output = String::from_utf8(output).expect("the loop must write utf-8 frames");
    output.split_inclusive('\n').map(str::to_owned).collect()
}

#[test]
fn an_answer_that_fills_a_line_is_sent_and_a_longer_one_is_refused() {
    let fitting = MAX_LINE_FRAME_BYTES - lines_for(0)[0].len();

    let lines = lines_for(fitting);
    assert_eq!(lines.len(), 2, "both calls must be answered");
    assert_eq!(lines[0].len(), MAX_LINE_FRAME_BYTES);
    let answer: ResponseEnvelope = ipc::decode(&lines[0]).expect("the answer must decode");
    assert!(matches!(
        answer.response,
        Response::Inspection(Err(InspectionUnavailable::ProviderFailed { .. }))
    ));

    let lines = lines_for(fitting + 1);
    assert_eq!(lines.len(), 2, "both calls must be answered");
    let refused: ResponseEnvelope = ipc::decode(&lines[0]).expect("the refusal must decode");
    assert_eq!(refused.id, Some(1), "the refusal answers its call");
    let Response::Invalid(reason) = refused.response else {
        panic!("expected a refusal, got {:?}", refused.response);
    };
    assert!(reason.contains("ask for less"), "{reason}");
    let stepped: ResponseEnvelope = ipc::decode(&lines[1]).expect("the step must decode");
    assert_eq!(stepped.id, Some(2));
    assert!(matches!(stepped.response, Response::Step(Ok(_))), "the game must go on");
}
