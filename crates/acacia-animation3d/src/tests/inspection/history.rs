//! The history tells how each playback went, and that its animator left.

use super::*;

#[test]
fn history_tells_how_each_playback_went() {
    let mut scene = scene(true);
    let idle = scene.play(IDLE, 0.0);
    scene.tick(1);
    let jump = scene.play(JUMP, 0.25);
    scene.tick(6);
    let fall = scene.play(FALL, 0.0);
    scene.tick(1);
    scene
        .animator()
        .stop_playback(fall, PlaybackStop::Immediate);
    scene.tick(1);

    assert_eq!(
        scene.events(),
        [
            PlaybackHistoryEvent::Started {
                handle: idle,
                owner: PlaybackOwner::NONE,
                asset: Some(scene.idle),
            },
            PlaybackHistoryEvent::Ended {
                handle: idle,
                result: PlaybackResult::Interrupted,
            },
            PlaybackHistoryEvent::Started {
                handle: jump,
                owner: PlaybackOwner::NONE,
                asset: Some(scene.jump),
            },
            PlaybackHistoryEvent::TransitionStarted {
                channel: CHANNEL,
                from: "Idle".into(),
                to: "Jump".into(),
            },
            PlaybackHistoryEvent::TransitionFinished {
                channel: CHANNEL,
                state: "Jump".into(),
            },
            PlaybackHistoryEvent::Ended {
                handle: jump,
                result: PlaybackResult::Completed,
            },
            PlaybackHistoryEvent::Started {
                handle: fall,
                owner: PlaybackOwner::NONE,
                asset: Some(scene.fall),
            },
            PlaybackHistoryEvent::Ended {
                handle: fall,
                result: PlaybackResult::Cancelled,
            },
        ]
    );
    let history = scene.history();
    assert!(history.windows(2).all(|pair| {
        pair[0].sequence + 1 == pair[1].sequence && pair[0].frame <= pair[1].frame
    }));
    let id = scene.app.world.get_entity_id(scene.entity).unwrap();
    assert!(history.iter().all(|entry| entry.entity == id));
}

#[test]
fn a_playback_its_owner_ended_between_two_readings_tells_how_it_ended() {
    let mut scene = scene(true);
    let owner = PlaybackOwner::from_raw(7);
    let fall = scene.play_as(FALL, 0.0, owner);
    scene.tick(1);
    scene.animator().release_owner(owner);
    scene.tick(1);

    let ended = PlaybackHistoryEvent::Ended {
        handle: fall,
        result: PlaybackResult::Cancelled,
    };
    assert_eq!(scene.events().last(), Some(&ended));

    scene.tick(1);
    assert!(
        scene
            .reading()
            .playbacks
            .iter()
            .all(|row| row.handle != fall)
    );
    let told = scene
        .events()
        .iter()
        .filter(|event| **event == ended)
        .count();
    assert_eq!(told, 1);
}

#[test]
fn an_animator_leaving_the_world_tears_its_reading_down() {
    let mut scene = scene(true);
    let fall = scene.play(FALL, 0.0);
    scene.tick(1);
    scene.app.world.despawn(scene.entity);
    scene.tick(1);

    let recorder = scene.app.world.resource::<AnimationInspectionRecorder>();
    assert_eq!(recorder.animators().count(), 0);
    assert_eq!(
        scene.events()[1..],
        [
            PlaybackHistoryEvent::Ended {
                handle: fall,
                result: PlaybackResult::TargetLost,
            },
            PlaybackHistoryEvent::TornDown,
        ]
    );
}
