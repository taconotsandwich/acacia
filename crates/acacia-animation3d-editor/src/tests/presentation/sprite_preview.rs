//! The preview's timing and playbacks against the runtime animator. Everything a
//! panel does with it is driven through the editor UI tests; what is here is what
//! those cannot see all of: every direction, a clip changing under a playing preview,
//! and how each playback ends.

use acacia_core::playback::{PlaybackHandle, PlaybackPhase, PlaybackResult, PlaybackRow};

use super::*;
use acacia_editor::state::{AnimationKeyView, AnimationLaneView};

pub(crate) fn panel(durations: &[f32], repeat_count: &str, direction: &str) -> AnimationPanelView {
    let mut start = 0.0;
    let keys = durations
        .iter()
        .enumerate()
        .map(|(index, duration)| {
            let key = AnimationKeyView {
                index,
                lane_index: 0,
                label: format!("Frame {index}"),
                value: format!("idle{index}"),
                source: String::new(),
                time: start,
                duration: *duration,
                problem: String::new(),
                sprite_asset: format!("sprite-{index}"),
            };
            start += duration;
            key
        })
        .collect();
    AnimationPanelView {
        asset_id: "clip".to_string(),
        asset_name: "clip".to_string(),
        context_label: String::new(),
        status_label: String::new(),
        clip_kind: String::new(),
        editable: true,
        duration: start,
        frame_duration: 0.0,
        sample_rate: 0.0,
        repeat_count: repeat_count.to_string(),
        loop_mode: String::new(),
        direction: direction.to_string(),
        lanes: vec![AnimationLaneView {
            index: 0,
            id: "sprite".to_string(),
            group: String::new(),
            name: String::new(),
            value_kind: String::new(),
            summary: String::new(),
            interpolation: String::new(),
            keys,
        }],
        problems: Vec::new(),
    }
}

const OWNER: PlaybackOwner = acacia_core::engine::playback_owner_from_raw(7);

fn begun(view: &AnimationPanelView) -> Player {
    let mut player = Player::new(AssetId::new(), view);
    player.begin(OWNER);
    player
}

fn frame(player: &Player) -> usize {
    acacia_animation2d::engine::animator_current_frame(&player.run.animator()).unwrap()
}

fn current(player: &Player) -> PlaybackHandle {
    player.run.animator().current_playback()
}

fn row(player: &Player, handle: PlaybackHandle) -> PlaybackRow {
    let rows = player.run.rows();
    rows.into_iter().find(|row| row.handle == handle).unwrap()
}

#[test]
fn holding_at_a_position_shows_the_frame_drawn_there_in_every_direction() {
    for direction in ["forward", "ping_pong", "reverse", "ping_pong_reverse"] {
        let view = panel(&[0.1, 0.2, 0.3], "0", direction);
        let mut player = begun(&view);
        for (position, expected) in [
            (0.0, 0),
            (0.05, 0),
            (0.1, 1),
            (0.25, 1),
            (0.3, 2),
            (0.59, 2),
            // The end of the timeline shows the last frame, not the next traversal.
            (0.6, 2),
        ] {
            player.hold_at(position);
            assert_eq!(frame(&player), expected, "{direction} at {position}");
            assert!(!player.is_playing());
        }
    }
}

#[test]
fn the_runtime_decides_the_order_frames_play_in() {
    for (direction, expected) in [
        ("forward", [0, 1, 2, 0, 1, 2]),
        ("reverse", [2, 1, 0, 2, 1, 0]),
        ("ping_pong", [0, 1, 2, 1, 0, 1]),
        ("ping_pong_reverse", [2, 1, 0, 1, 2, 1]),
    ] {
        let view = panel(&[0.1, 0.1, 0.1], "0", direction);
        let mut player = begun(&view);
        player.play();
        // Half a frame in, so that no sample lands on a boundary between two frames.
        player.advance(0.05);
        let mut seen = vec![frame(&player)];
        for _ in 1..expected.len() {
            assert!(player.advance(0.1), "{direction} moved on every frame");
            seen.push(frame(&player));
        }
        assert_eq!(seen, expected, "{direction}");
    }
}

#[test]
fn a_finite_clip_stops_when_it_plays_out_and_plays_again_from_the_start() {
    let view = panel(&[0.1, 0.1], "1", "forward");
    let mut player = begun(&view);
    player.play();
    assert!(player.advance(0.5));
    assert!(!player.is_playing());
    assert_eq!(frame(&player), 1);
    assert_eq!(player.view("clip", &view).total_label, "Total 0.2s");

    player.play();
    assert!(player.is_playing());
    assert_eq!(frame(&player), 0);
}

#[test]
fn speed_scales_the_animators_own_time() {
    let view = panel(&[0.1, 0.1], "0", "forward");
    let mut player = begun(&view);
    player.set_speed(2.0);
    player.play();
    assert!(player.advance(0.05));
    assert_eq!(frame(&player), 1);
    assert_eq!(player.view("clip", &view).total_label, "0.2s per cycle");
}

#[test]
fn a_changed_clip_plays_under_the_running_playback_and_keeps_its_place() {
    let before = panel(&[0.1, 0.1], "0", "forward");
    let mut player = begun(&before);
    player.set_speed(2.0);
    player.play();
    player.advance(0.05);
    let time = player.run.animator().time();
    let playback = current(&player);

    let after = panel(&[0.1, 0.1, 0.1], "0", "reverse");
    player.follow(&after);
    assert_eq!(current(&player), playback, "a hot reload, not a new playback");
    let animator = player.run.animator();
    assert_eq!(animator.time(), time);
    assert_eq!(animator.speed(), 2.0);
    assert!(animator.is_playing());
    let clip = acacia_animation2d::engine::animator_animation(&animator).get().unwrap();
    assert_eq!(acacia_animation2d::engine::clip_frames(&clip).len(), 3);
    assert_eq!(
        acacia_animation2d::engine::clip_direction(&clip),
        PlaybackDirection::Reverse
    );
}

#[test]
fn a_clip_that_cannot_play_says_why_and_recovers_when_fixed() {
    let good = panel(&[0.1], "0", "forward");
    let mut player = begun(&good);
    player.play();

    for (bad, expected) in [
        (panel(&[], "0", "forward"), "The clip has no frames to play."),
        (
            panel(&[0.0], "0", "forward"),
            "Frame 0 has no positive duration to play.",
        ),
        (
            panel(&[0.1], "many", "forward"),
            "Repeat count \"many\" is not a count.",
        ),
        (
            panel(&[0.1], "0", "sideways"),
            "Direction \"sideways\" is not a direction.",
        ),
    ] {
        player.follow(&bad);
        let view = player.view("clip", &bad);
        assert!(!view.playable);
        assert!(!view.playing);
        assert_eq!(view.problem, expected);
        player.play();
        assert!(!player.advance(0.1));
    }

    player.follow(&good);
    assert!(player.view("clip", &good).playable);
}

#[test]
fn the_view_names_the_frame_the_animator_resolved() {
    let view = panel(&[0.1, 0.1], "0", "reverse");
    let player = begun(&view);
    let shown = player.view("clip", &view);
    assert_eq!(shown.frame, Some(1));
    assert_eq!(shown.frame_label, "Frame 1 · idle1");
    assert_eq!(shown.frame_asset, "sprite-1");
    assert_eq!(player.playhead(), Some(0.1));
}

#[test]
fn a_preview_plays_under_a_handle_its_owner_holds_as_the_asset_the_panel_shows() {
    let view = panel(&[0.25, 0.25], "0", "forward");
    let asset = AssetId::new();
    let mut player = Player::new(asset, &view);
    player.begin(OWNER);

    let handle = current(&player);
    assert!(handle.is_valid());
    let held = row(&player, handle);
    assert_eq!(held.owner, OWNER);
    assert_eq!(held.asset, Some(asset));
    assert_eq!(held.time, Some(0.0));
    assert_eq!(held.phase, PlaybackPhase::Paused);
    assert_eq!(held.result, PlaybackResult::Active);

    player.play();
    player.advance(0.125);
    assert_eq!(current(&player), handle, "resuming is the same playback");
    let playing = row(&player, handle);
    assert_eq!(playing.time, Some(0.125));
    assert_eq!(playing.progress, Some(0.25));
    assert_eq!(playing.phase, PlaybackPhase::Playing);
    assert_eq!(playing.result, PlaybackResult::Active);
}

#[test]
fn interrupting_ends_the_playback_cancelled_on_the_frame_it_reached() {
    let view = panel(&[0.125, 0.125], "0", "forward");
    let mut player = begun(&view);
    player.play();
    player.advance(0.1875);
    let handle = current(&player);

    player.interrupt();

    let ended = row(&player, handle);
    assert_eq!(ended.result, PlaybackResult::Cancelled);
    assert_eq!(ended.phase, PlaybackPhase::Holding);
    assert_eq!(ended.time, Some(0.1875));
    assert!(!player.is_playing());
    assert_eq!(frame(&player), 1);

    assert!(!player.advance(0.5), "nothing runs to move it");
    assert_eq!(frame(&player), 1);
    assert_eq!(row(&player, handle).result, PlaybackResult::Cancelled);
}

#[test]
fn playing_on_after_an_interrupt_is_another_playback_from_the_same_place() {
    let view = panel(&[0.125, 0.125], "0", "forward");
    let mut player = begun(&view);
    player.play();
    player.advance(0.1875);
    let cancelled = current(&player);
    player.interrupt();

    player.play();

    let next = current(&player);
    assert_ne!(next, cancelled);
    assert!(player.is_playing());
    assert_eq!(row(&player, next).time, Some(0.1875));
    assert_eq!(row(&player, next).result, PlaybackResult::Active);
    assert_eq!(row(&player, cancelled).result, PlaybackResult::Cancelled);
    assert_eq!(row(&player, cancelled).phase, PlaybackPhase::Ended);
}

#[test]
fn restarting_interrupts_what_played_and_a_finished_clip_starts_another() {
    let view = panel(&[0.125, 0.125], "1", "forward");
    let mut player = begun(&view);
    player.play();
    player.advance(0.125);
    let first = current(&player);

    player.restart();
    let second = current(&player);
    assert_ne!(second, first);
    assert_eq!(row(&player, first).result, PlaybackResult::Interrupted);
    assert_eq!(row(&player, second).time, Some(0.0));

    player.advance(1.0);
    assert_eq!(row(&player, second).result, PlaybackResult::Completed);

    player.play();
    let third = current(&player);
    assert_ne!(third, second);
    assert_eq!(row(&player, third).time, Some(0.0));
    assert_eq!(row(&player, second).result, PlaybackResult::Completed);
}

#[test]
fn a_clip_that_cannot_play_loses_its_playback_and_a_fixed_one_plays_under_another() {
    let good = panel(&[0.125], "0", "forward");
    let mut player = begun(&good);
    player.play();
    let lost = current(&player);

    player.follow(&panel(&[], "0", "forward"));
    assert_eq!(row(&player, lost).result, PlaybackResult::TargetLost);
    assert!(!player.is_playing());

    player.follow(&good);
    let next = current(&player);
    assert_ne!(next, lost);
    assert_eq!(row(&player, next).result, PlaybackResult::Active);
    assert_eq!(row(&player, next).phase, PlaybackPhase::Paused);
    assert_eq!(row(&player, lost).result, PlaybackResult::TargetLost);
}
