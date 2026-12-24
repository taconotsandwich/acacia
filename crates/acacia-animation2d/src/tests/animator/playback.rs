use std::sync::Arc;

use acacia_core::playback::{PLAYBACK_RESULT_RETENTION, PlaybackContribution, PlaybackOwner, PlaybackResult};
use acacia_loader::AssetError;

use super::*;

const OWNER: PlaybackOwner = acacia_core::engine::playback_owner_from_raw(7);

fn owned() -> SpritePlayOptions {
    SpritePlayOptions {
        owner: OWNER,
        ..SpritePlayOptions::default()
    }
}

fn animator(clip: SpriteAnimationClip) -> (SpriteAnimator, Handle<SpriteAnimationClip>) {
    let handle = loaded_handle(clip);
    (SpriteAnimator::new(handle.clone()), handle)
}

#[test]
fn a_finite_clip_reads_completed_after_its_pulse_has_gone() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 1));
    let playback = player.play_owned_handle(clip, owned());
    assert_eq!(player.query_playback(playback).result, PlaybackResult::Active);

    player.tick(0.25);
    assert!(player.just_finished());
    player.tick(0.1);
    player.tick(0.1);

    assert!(!player.just_finished());
    assert_eq!(
        player.query_playback(playback),
        PlaybackStatus {
            result: PlaybackResult::Completed,
            contribution: PlaybackContribution::Active,
        },
        "a completed playback holds its last frame",
    );
}

#[test]
fn a_new_request_interrupts_what_it_replaces_and_withdraws_its_frame() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    let first = player.play_owned_handle(clip.clone(), owned());
    let second = player.play_owned_handle(clip.clone(), owned());

    assert_eq!(
        player.query_playback(first),
        PlaybackStatus {
            result: PlaybackResult::Interrupted,
            contribution: PlaybackContribution::None,
        },
    );
    assert_eq!(player.query_playback(second).result, PlaybackResult::Active);

    player.play_handle(clip);
    assert_eq!(
        player.query_playback(second).result,
        PlaybackResult::Interrupted,
        "a direct play takes over too",
    );
    assert!(player.is_playing());
}

#[test]
fn a_new_request_withdraws_a_completed_playback_without_changing_its_result() {
    let (mut player, clip) = animator(forward_animation(1, 0.1, 1));
    let first = player.play_owned_handle(clip.clone(), owned());
    player.tick(0.2);

    let second = player.play_owned_handle(clip, owned());

    assert_eq!(
        player.query_playback(first),
        PlaybackStatus {
            result: PlaybackResult::Completed,
            contribution: PlaybackContribution::None,
        },
    );
    assert_eq!(player.query_playback(second).result, PlaybackResult::Active);
}

#[test]
fn a_rejecting_request_leaves_what_is_running_alone() {
    let (mut player, running) = animator(forward_animation(2, 0.1, 0));
    let other = loaded_handle(forward_animation(4, 0.1, 0));
    let first = player.play_owned_handle(running.clone(), owned());
    player.tick(0.15);
    player.pause();

    let rejected = player.play_owned_handle(
        other.clone(),
        SpritePlayOptions {
            replacement: SpriteReplacement::Reject,
            speed: 3.0,
            ..owned()
        },
    );

    assert_eq!(
        player.query_playback(rejected),
        PlaybackStatus {
            result: PlaybackResult::Rejected,
            contribution: PlaybackContribution::None,
        },
    );
    assert_eq!(
        player.query_playback(first).result,
        PlaybackResult::Active,
        "a paused playback is still running",
    );
    assert_eq!(player.animation().id(), running.id());
    assert_eq!(player.time(), 0.15);
    assert_eq!(player.speed(), 1.0);

    player.stop_playback(first);
    let admitted = player.play_owned_handle(
        other.clone(),
        SpritePlayOptions {
            replacement: SpriteReplacement::Reject,
            ..owned()
        },
    );
    assert_eq!(
        player.query_playback(admitted).result,
        PlaybackResult::Active,
        "nothing is running once it has ended",
    );
    assert_eq!(player.animation().id(), other.id());
}

#[test]
fn a_rejecting_request_respects_a_direct_play() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    player.play_handle(clip.clone());

    let rejected = player.play_owned_handle(
        clip,
        SpritePlayOptions {
            replacement: SpriteReplacement::Reject,
            ..owned()
        },
    );

    assert_eq!(player.query_playback(rejected).result, PlaybackResult::Rejected);
}

#[test]
fn stopping_holds_the_frame_and_later_results_do_not_overwrite_it() {
    let (mut player, clip) = animator(forward_animation(4, 0.1, 1));
    let playback = player.play_owned_handle(clip.clone(), owned());
    player.tick(0.25);

    player.stop_playback(playback);

    assert!(!player.is_playing());
    assert_eq!(player.resolved_frame(), Some(2));
    assert_eq!(
        player.query_playback(playback),
        PlaybackStatus {
            result: PlaybackResult::Cancelled,
            contribution: PlaybackContribution::Active,
        },
    );

    player.resume();
    player.tick(1.0);
    assert_eq!(
        player.query_playback(playback).result,
        PlaybackResult::Cancelled,
        "the first terminal result is final",
    );

    let other = player.play_owned_handle(clip, owned());
    player.stop_playback(playback);
    assert!(player.is_playing(), "a stale stop leaves the new one alone");
    assert_eq!(player.query_playback(other).result, PlaybackResult::Active);
}

#[test]
fn a_failed_clip_loses_the_playback() {
    let failed = Handle::<SpriteAnimationClip>::new(AssetId::new());
    let mut player = SpriteAnimator::new(failed.clone());
    let playback = player.play_owned_handle(failed.clone(), owned());

    player.tick(0.1);
    assert_eq!(
        player.query_playback(playback).result,
        PlaybackResult::Active,
        "a clip that has not loaded yet only holds",
    );

    assert!(acacia_loader::engine::handle_set_loading(&failed));
    assert!(acacia_loader::engine::handle_set_failed(
        &failed,
        Arc::new(AssetError::NotFound("clip".into()))
    ));
    player.tick(0.1);

    assert_eq!(player.query_playback(playback), PlaybackStatus::TARGET_LOST);
    assert!(!player.is_playing());
}

#[test]
fn a_missing_clip_loses_the_playback() {
    let missing = Handle::<SpriteAnimationClip>::new(AssetId::new());
    let mut player = SpriteAnimator::new(missing.clone());
    let playback = player.play_owned_handle(missing.clone(), owned());

    assert!(acacia_loader::engine::handle_set_missing(&missing));
    player.tick(0.1);

    assert_eq!(player.query_playback(playback), PlaybackStatus::TARGET_LOST);
}

#[test]
fn a_clip_with_nothing_to_traverse_loses_the_playback() {
    let (mut player, clip) = animator(forward_animation(0, 0.1, 1));
    let playback = player.play_owned_handle(clip, owned());

    player.tick(0.1);

    assert_eq!(player.query_playback(playback), PlaybackStatus::TARGET_LOST);
    assert!(!player.is_playing());
}

#[test]
fn a_direct_play_on_a_failed_clip_keeps_its_state() {
    let failed = Handle::<SpriteAnimationClip>::new(AssetId::new());
    let mut player = SpriteAnimator::new(failed.clone());
    player.play_handle(failed.clone());

    assert!(acacia_loader::engine::handle_set_loading(&failed));
    assert!(acacia_loader::engine::handle_set_failed(
        &failed,
        Arc::new(AssetError::NotFound("clip".into()))
    ));
    player.tick(0.1);

    assert!(player.is_playing());
}

#[test]
fn seek_speed_and_pause_leave_the_playback_running() {
    let (mut player, clip) = animator(forward_animation(4, 0.1, 1));
    let playback = player.play_owned_handle(clip, SpritePlayOptions { speed: 2.0, ..owned() });
    assert_eq!(player.speed(), 2.0);

    player.tick(0.05);
    assert_eq!(player.resolved_frame(), Some(1), "the owned speed applies");

    player.seek(0.35);
    assert_eq!(player.resolved_frame(), Some(3));
    player.pause();
    player.tick(1.0);
    assert_eq!(player.time(), 0.35, "a pause holds the playhead");
    assert_eq!(player.query_playback(playback).result, PlaybackResult::Active);

    player.resume();
    player.set_speed(-1.0);
    player.tick(0.5);
    assert_eq!(player.time(), 0.0);
    assert_eq!(
        player.query_playback(playback).result,
        PlaybackResult::Completed,
        "playing back to the start completes the same way",
    );
}

#[test]
fn seeking_a_completed_playback_does_not_revive_it() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 1));
    let playback = player.play_owned_handle(clip, owned());
    player.tick(1.0);

    player.seek(0.0);
    player.resume();
    player.tick(0.05);

    assert!(player.is_playing());
    assert_eq!(player.query_playback(playback).result, PlaybackResult::Completed);
}

#[test]
fn direction_and_repeat_decide_when_the_playback_completes() {
    for (direction, repeat) in [
        (PlaybackDirection::Forward, 2),
        (PlaybackDirection::Reverse, 1),
        (PlaybackDirection::PingPong, 1),
        (PlaybackDirection::PingPong, 2),
        (PlaybackDirection::PingPongReverse, 2),
    ] {
        let clip = make_animation(3, 0.1, repeat, direction);
        let duration = clip.playback_duration().expect("finite");
        let (mut player, clip) = animator(clip);
        let playback = player.play_owned_handle(clip, owned());

        player.tick(duration - 0.01);
        assert_eq!(
            player.query_playback(playback).result,
            PlaybackResult::Active,
            "{direction:?} {repeat}",
        );
        player.tick(0.02);
        assert_eq!(
            player.query_playback(playback).result,
            PlaybackResult::Completed,
            "{direction:?} {repeat}",
        );
    }
}

#[test]
fn an_indefinite_clip_runs_until_stopped() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    let playback = player.play_owned_handle(clip, owned());

    player.tick(100.0);

    assert_eq!(player.query_playback(playback).result, PlaybackResult::Active);
}

#[test]
fn releasing_a_handle_reclaims_its_result_and_keeps_it_playing() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 1));
    let playback = player.play_owned_handle(clip, owned());

    player.release_playback(playback);

    assert_eq!(player.query_playback(playback), PlaybackStatus::UNKNOWN);
    assert!(player.is_playing());
    player.tick(1.0);
    assert!(player.just_finished());
    assert_eq!(player.query_playback(playback), PlaybackStatus::UNKNOWN);
}

#[test]
fn releasing_the_owner_stops_its_playback_and_reclaims_every_result() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    let finished = player.play_owned_handle(clip.clone(), owned());
    let running = player.play_owned_handle(clip, owned());
    player.tick(0.05);

    player.release_owner(OWNER);

    assert!(!player.is_playing());
    assert_eq!(player.time(), 0.05, "the frame it reached stays");
    assert_eq!(player.query_playback(finished), PlaybackStatus::UNKNOWN);
    assert_eq!(player.query_playback(running), PlaybackStatus::UNKNOWN);
}

#[test]
fn releasing_another_owner_leaves_the_playback_running() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    let playback = player.play_owned_handle(clip, owned());

    player.release_owner(acacia_core::engine::playback_owner_from_raw(8));
    player.release_owner(PlaybackOwner::NONE);

    assert!(player.is_playing());
    assert_eq!(player.query_playback(playback).result, PlaybackResult::Active);
}

#[test]
fn releasing_nobody_does_not_stop_a_direct_play() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    player.play_handle(clip);

    player.release_owner(acacia_core::engine::playback_owner_from_raw(8));

    assert!(player.is_playing());
}

#[test]
fn a_reserved_handle_reads_active_until_its_request_applies() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    let reserved = player.issue_playback();
    assert_eq!(
        player.query_playback(reserved),
        PlaybackStatus {
            result: PlaybackResult::Active,
            contribution: PlaybackContribution::None,
        },
    );
    assert!(!player.is_playing());

    player.play_owned_as(reserved, clip.clone(), owned());

    assert!(player.is_playing());
    assert_eq!(
        player.query_playback(reserved).contribution,
        PlaybackContribution::Active
    );

    player.pause();
    player.play_owned_as(reserved, clip, owned());
    assert!(!player.is_playing(), "a handle starts only one playback");
}

#[test]
fn results_are_bounded() {
    let (mut player, clip) = animator(forward_animation(2, 0.1, 0));
    let oldest = player.play_owned_handle(clip.clone(), owned());
    let mut latest = oldest;
    for _ in 0..=PLAYBACK_RESULT_RETENTION + 1 {
        latest = player.play_owned_handle(clip.clone(), owned());
    }

    assert_eq!(player.query_playback(oldest), PlaybackStatus::UNKNOWN);
    assert_eq!(player.query_playback(latest).result, PlaybackResult::Active);
}
