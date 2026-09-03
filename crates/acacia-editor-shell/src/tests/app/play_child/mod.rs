//! What an editor with no play child does when play is asked of it.
//!
//! The shell installs a backend at startup whether or not a child was found, so
//! the interesting case is the one with nothing behind it: it must be installable
//! (the session asks a backend whether it is active before accepting it), it must
//! refuse every call that needed the child with the reason there is none rather
//! than with a generic "no backend", and it must still let a stop go through --
//! the shell runs one after a failed enter.

use acacia_editor::play::PlayModeBackend;

use super::PlayChild;

/// The reason for a missing child, as the person who pressed Play would read it.
const REASON: &str =
    "play mode is unavailable: there is no play child at /nowhere/acacia-play-child";

#[test]
fn an_editor_without_a_play_child_refuses_play_with_the_reason() {
    let mut backend = PlayChild::Unavailable(REASON.to_string());

    assert!(
        !backend.is_active(),
        "a backend with no child has no session, and must say so rather than refuse the question"
    );
    assert!(
        !backend.scripts_loaded(),
        "a backend with no child has loaded no scripts"
    );

    // The shell sizes the play viewport before it enters, so this is the call
    // the Play button actually fails on.
    for refusal in [
        backend.set_viewport_size(320, 200).expect_err("sizing"),
        backend.step(1).expect_err("stepping"),
        backend.send_text("hello").expect_err("text input"),
    ] {
        assert_eq!(
            refusal.to_string(),
            REASON,
            "a refused play call must name the missing child"
        );
    }
    assert_eq!(
        backend.snapshot().expect_err("snapshot").to_string(),
        REASON,
        "an observing call must be refused with the same reason as a driving one"
    );
    assert_eq!(
        backend.input_state().expect_err("input state").to_string(),
        REASON,
        "an observing call must be refused with the same reason as a driving one"
    );

    backend
        .exit()
        .expect("stopping a session that never started must succeed");
}
