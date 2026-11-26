use crate::play::PlaySessionState;
use crate::session::fixture::{FixtureBackend, play_session};

use super::*;

#[test]
fn entering_and_leaving_play_reach_every_preview() {
    let (_temp, mut session) = play_session(FixtureBackend::default());
    let (_, by_default) = open(&mut session, PreviewSubject::World, Default::default());
    let (_, kept) = open(
        &mut session,
        PreviewSubject::Asset(AssetId::new()),
        FixturePreview::keeping(&[PreviewEvent::PlayEntered]),
    );

    session.enter_play_mode().unwrap();
    assert_eq!(heard(&by_default), torn_down_by(PreviewEvent::PlayEntered));
    assert_eq!(heard(&kept), vec![Heard::Event(PreviewEvent::PlayEntered)]);

    session.step_play_mode(1).unwrap();
    session.pause_play_mode().unwrap();
    session.resume_play_mode().unwrap();
    assert_eq!(
        heard(&kept).len(),
        1,
        "only crossing the line between stopped and running is an event"
    );

    session.exit_play_mode().unwrap();
    assert_eq!(
        heard(&kept),
        vec![
            Heard::Event(PreviewEvent::PlayEntered),
            Heard::Event(PreviewEvent::PlayExited),
            Heard::TornDown(Some(PreviewEvent::PlayExited)),
        ]
    );
    assert!(session.preview_owners().is_empty());
}

#[test]
fn a_default_preview_ends_on_the_first_event_that_reaches_it() {
    let (_temp, mut session) = play_session(FixtureBackend::default());
    session.open_preview(
        "test.default",
        PreviewSubject::World,
        Box::new(DefaultPreview),
    );

    session.enter_play_mode().unwrap();

    assert!(session.preview_owners().is_empty());
}

#[test]
fn a_refused_play_enter_is_not_an_event() {
    let (_temp, mut session) = play_session(FixtureBackend {
        fail_enter: true,
        ..Default::default()
    });
    let (_, log) = open(&mut session, PreviewSubject::World, Default::default());

    assert!(session.enter_play_mode().is_err());

    assert!(heard(&log).is_empty());
    assert_eq!(session.preview_owners().len(), 1);
}

#[test]
fn a_run_that_dies_inside_a_step_counts_as_leaving_play() {
    let (_temp, mut session) = play_session(FixtureBackend {
        fail_step: true,
        ..Default::default()
    });
    let (_, log) = open(
        &mut session,
        PreviewSubject::World,
        FixturePreview::keeping(&[PreviewEvent::PlayEntered]),
    );
    session.enter_play_mode().unwrap();

    assert!(session.step_play_mode(1).is_err());

    assert_eq!(session.play_session_state(), PlaySessionState::Failed);
    assert_eq!(
        heard(&log),
        vec![
            Heard::Event(PreviewEvent::PlayEntered),
            Heard::Event(PreviewEvent::PlayExited),
            Heard::TornDown(Some(PreviewEvent::PlayExited)),
        ]
    );
}

#[test]
fn stopping_play_for_a_script_reload_counts_as_leaving_play() {
    let (_temp, mut session) = play_session(FixtureBackend::default());
    session.enter_play_mode().unwrap();
    let (_, opened_during_play) = open(&mut session, PreviewSubject::World, Default::default());

    session.stop_play_for_script_reload().unwrap();

    assert_eq!(
        heard(&opened_during_play),
        torn_down_by(PreviewEvent::PlayExited)
    );
}

fn close_world_document(session: &mut EditorSession) {
    session.close_world_document();
}

#[test]
fn a_teardown_that_fires_another_event_runs_once_and_does_not_repeat_its_siblings() {
    let (_temp, mut session) = play_session(FixtureBackend::default());
    let closer = FixturePreview {
        on_tear_down: Some(close_world_document),
        ..Default::default()
    };
    let (_, closer) = open(&mut session, PreviewSubject::World, closer);
    let (_, sibling) = open(&mut session, PreviewSubject::World, Default::default());

    // Play entered ends the closer, whose teardown closes the world. That
    // second event reaches the sibling before the first one gets to it.
    session.enter_play_mode().unwrap();

    assert_eq!(heard(&closer), torn_down_by(PreviewEvent::PlayEntered));
    assert_eq!(heard(&sibling), torn_down_by(PreviewEvent::DocumentClosed));
    assert!(session.preview_owners().is_empty());
}
