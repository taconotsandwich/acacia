//! What the proxy makes of an answer it cannot use: one of the wrong shape, one
//! to another request, or a stream that ends before the answer comes.

use super::*;

#[test]
fn an_answer_of_the_wrong_shape_fails_the_call_and_keeps_the_channel() {
    let (mut backend, peer) = connect(answer_with_a_predicate);

    let stepped = backend
        .step(1)
        .expect_err("a predicate answer to a step must not be read as frames");
    let message = stepped.to_string();
    assert!(
        message.contains("Step") && message.contains("Flag"),
        "the failure must name the call and what came back, got {message}"
    );

    // The child stayed in sync -- one answer per request -- so the next call
    // reaches it and fails on its own terms.
    let exited = backend
        .exit()
        .expect_err("a predicate answer to an exit must not be read as an acknowledgement");
    assert!(
        exited.to_string().contains("Ack"),
        "the second failure must name its own call, got {exited}"
    );

    drop(backend);
    assert_eq!(peer.conversation().len(), 3, "both calls must have been sent");
}

#[test]
fn an_entry_answered_by_a_program_of_the_other_role_names_both() {
    fn entered_by(role: RuntimeRole, id: u64) -> Option<ResponseEnvelope> {
        let result = Ok(PlayStepResult::default());
        Some(ResponseEnvelope::to(id, Response::Entered { role, result }))
    }
    let programs: [(RuntimeRole, Answer); 2] = [
        (RuntimeRole::Client, |id, _| entered_by(RuntimeRole::Client, id)),
        (RuntimeRole::Server, |id, _| entered_by(RuntimeRole::Server, id)),
    ];
    for (program, answer) in programs {
        for game in [RuntimeRole::Client, RuntimeRole::Server] {
            let (mut backend, peer) = connect(answer);

            let entered = backend.enter(PlaySessionStart {
                role: game,
                ..PlaySessionStart::new(&minimal_world(), Path::new("/projects/demo"))
            });

            if game == program {
                entered.unwrap_or_else(|error| panic!("a {} must enter: {error}", game.as_str()));
            } else {
                let error = entered.expect_err("the other role's program must not play the game");
                assert_eq!(
                    error.to_string(),
                    format!(
                        "the game to start is a {}, and the Play program is a {}'s",
                        game.as_str(),
                        program.as_str()
                    )
                );
            }
            drop(backend);
            assert_eq!(peer.conversation().len(), 2, "the entry must be asked for once");
        }
    }
}

#[test]
fn an_entry_answered_as_a_step_fails() {
    let (mut backend, peer) = connect(|id, _| {
        let stepped = Response::Step(Ok(PlayStepResult::default()));
        Some(ResponseEnvelope::to(id, stepped))
    });

    let error = backend
        .enter(PlaySessionStart::new(&minimal_world(), Path::new("/projects/demo")))
        .expect_err("a step answer names no role");

    let message = error.to_string();
    assert!(message.contains("Enter") && message.contains("Step"), "{message}");
    drop(backend);
    assert_eq!(peer.conversation().len(), 2, "the entry must be asked for once");
}

#[test]
fn a_rejected_frame_is_reported_as_the_child_read_it() {
    let (mut backend, peer) = connect(answer_invalid);

    let error = backend
        .set_viewport(sized(1, 1))
        .expect_err("an invalid-frame answer must fail the call");
    assert!(
        error.to_string().contains("that frame is not a request"),
        "the child's own words must reach the host, got {error}"
    );

    drop(backend);
    assert_eq!(peer.conversation().len(), 2, "the channel must stay open");
}

#[test]
fn an_answer_to_another_request_retires_the_channel() {
    let (mut backend, peer) = connect(answer_with_a_foreign_id);

    let error = backend
        .exit()
        .expect_err("an answer carrying another id must fail the call");
    let message = error.to_string();
    assert!(
        message.contains("request 1") && message.contains("101"),
        "the failure must name both ids, got {message}"
    );

    // The answer stream is no longer in step with the calls, so nothing further
    // is written: the next call repeats the failure that retired the channel.
    assert_eq!(
        backend
            .snapshot()
            .expect_err("a retired channel must refuse")
            .to_string(),
        message,
        "a retired channel must keep reporting the failure that retired it"
    );
    assert!(
        !backend.is_active(),
        "a predicate on a retired channel must read as inactive"
    );

    drop(backend);
    assert_eq!(
        peer.conversation(),
        vec!["1 Exit"],
        "no request may follow the one that retired the channel"
    );
}

#[test]
fn an_answer_stream_that_ends_mid_call_fails_the_call() {
    let (mut backend, peer) = connect(answer_nothing);

    let error = backend
        .step(1)
        .expect_err("an unanswered call must fail rather than block");
    let message = error.to_string();
    assert!(
        message.contains("closed its answer stream"),
        "the failure must say the stream ended, got {message}"
    );
    assert_eq!(
        backend
            .snapshot()
            .expect_err("a retired channel must refuse")
            .to_string(),
        message
    );

    drop(backend);
    assert_eq!(peer.conversation(), vec!["1 Step 1"]);
}
