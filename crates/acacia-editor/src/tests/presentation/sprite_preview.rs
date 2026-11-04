//! The preview's timing against the runtime animator. Everything a panel does with
//! it is driven through the editor UI tests; what is here is the arithmetic those
//! cannot see all of: every direction, and a clip changing under a playing preview.

use super::*;
use crate::state::{AnimationKeyView, AnimationLaneView};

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

fn frame(player: &Player) -> usize {
    player.animator.as_ref().unwrap().current_frame().unwrap()
}

#[test]
fn holding_at_a_position_shows_the_frame_drawn_there_in_every_direction() {
    for direction in ["forward", "ping_pong", "reverse", "ping_pong_reverse"] {
        let view = panel(&[0.1, 0.2, 0.3], "0", direction);
        let mut player = Player::new(&view);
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
        let mut player = Player::new(&view);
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
    let mut player = Player::new(&view);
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
    let mut player = Player::new(&view);
    player.set_speed(2.0);
    player.play();
    assert!(player.advance(0.05));
    assert_eq!(frame(&player), 1);
    assert_eq!(player.view("clip", &view).total_label, "0.2s per cycle");
}

#[test]
fn a_changed_clip_replaces_the_animator_and_keeps_its_place() {
    let before = panel(&[0.1, 0.1], "0", "forward");
    let mut player = Player::new(&before);
    player.set_speed(2.0);
    player.play();
    player.advance(0.05);
    let time = player.animator.as_ref().unwrap().time();

    let after = panel(&[0.1, 0.1, 0.1], "0", "reverse");
    player.follow(&after);
    let animator = player.animator.as_ref().unwrap();
    assert_eq!(animator.time(), time);
    assert_eq!(animator.speed(), 2.0);
    assert!(animator.is_playing());
    let clip = animator.animation().get().unwrap();
    assert_eq!(clip.frames.len(), 3);
    assert_eq!(clip.direction, PlaybackDirection::Reverse);
}

#[test]
fn a_clip_that_cannot_play_says_why_and_recovers_when_fixed() {
    let good = panel(&[0.1], "0", "forward");
    let mut player = Player::new(&good);
    player.play();

    for (bad, expected) in [
        (
            panel(&[], "0", "forward"),
            "The clip has no frames to play.",
        ),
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
    let player = Player::new(&view);
    let shown = player.view("clip", &view);
    assert_eq!(shown.frame, Some(1));
    assert_eq!(shown.frame_label, "Frame 1 · idle1");
    assert_eq!(shown.frame_asset, "sprite-1");
    assert_eq!(player.playhead(), Some(0.1));
}
