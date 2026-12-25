use crate::clip_cursor::{
    ClipPlaybackCursor, ClipTiming, FrameOffsetsError, PlaybackDirection, PlaybackStep, build_frame_offsets,
    playback_cycle_duration, playback_frame_at, playback_repeat_duration,
};

#[test]
fn build_frame_offsets_validates_positive_finite_durations() {
    assert_eq!(
        build_frame_offsets(&[0.125, 0.25], 0, PlaybackDirection::Forward),
        Ok(vec![0.0, 0.125, 0.375])
    );
    assert_eq!(
        build_frame_offsets(&[0.1, 0.2], 0, PlaybackDirection::Forward),
        Ok(vec![0.0, 0.1, 0.3])
    );
    assert_eq!(
        build_frame_offsets(&[0.1, 0.0], 0, PlaybackDirection::Forward),
        Err(FrameOffsetsError::InvalidDuration {
            frame: 1,
            duration: 0.0
        })
    );
    assert_eq!(
        build_frame_offsets(&[f32::MAX, f32::MAX], 1, PlaybackDirection::Forward),
        Err(FrameOffsetsError::Overflow)
    );
}

#[test]
fn ping_pong_repeat_counts_match_directional_traversals() {
    let offsets = [0.0, 1.0, 2.0, 3.0, 4.0];
    assert_eq!(
        playback_repeat_duration(&offsets, 1, PlaybackDirection::PingPong),
        Some(4.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPong),
        Some(7.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 3, PlaybackDirection::PingPong),
        Some(10.0)
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 1, PlaybackDirection::PingPong, 4),
        [0, 1, 2, 3]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 2, PlaybackDirection::PingPong, 7),
        [0, 1, 2, 3, 2, 1, 0]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 3, PlaybackDirection::PingPong, 10),
        [0, 1, 2, 3, 2, 1, 0, 1, 2, 3]
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 1, PlaybackDirection::PingPong),
        Some(3)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 2, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 3, PlaybackDirection::PingPong),
        Some(3)
    );
}

#[test]
fn ping_pong_reverse_repeat_counts_match_directional_traversals() {
    let offsets = [0.0, 1.0, 2.0, 3.0, 4.0];
    assert_eq!(
        playback_repeat_duration(&offsets, 1, PlaybackDirection::PingPongReverse),
        Some(4.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPongReverse),
        Some(7.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 3, PlaybackDirection::PingPongReverse),
        Some(10.0)
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 1, PlaybackDirection::PingPongReverse, 4),
        [3, 2, 1, 0]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 2, PlaybackDirection::PingPongReverse, 7),
        [3, 2, 1, 0, 1, 2, 3]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 3, PlaybackDirection::PingPongReverse, 10),
        [3, 2, 1, 0, 1, 2, 3, 2, 1, 0]
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 1, PlaybackDirection::PingPongReverse),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 2, PlaybackDirection::PingPongReverse),
        Some(3)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 3, PlaybackDirection::PingPongReverse),
        Some(0)
    );
}

#[test]
fn non_uniform_ping_pong_keeps_each_endpoint_duration() {
    let offsets = [0.0, 0.1, 0.3, 0.6];
    let cycle = playback_cycle_duration(&offsets, PlaybackDirection::PingPong).unwrap();
    assert!((cycle - 0.8).abs() < 1e-6);
    assert_eq!(
        playback_frame_at(cycle, &offsets, 0, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(cycle, &offsets, 0, PlaybackDirection::PingPongReverse),
        Some(2)
    );

    let ping_pong_duration = playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPong).unwrap();
    let reverse_duration = playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPongReverse).unwrap();
    assert!((ping_pong_duration - 0.9).abs() < 1e-6);
    assert!((reverse_duration - 1.1).abs() < 1e-6);
    assert_eq!(
        playback_frame_at(0.6, &offsets, 2, PlaybackDirection::PingPong),
        Some(1)
    );
    assert_eq!(
        playback_frame_at(0.85, &offsets, 2, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(0.6, &offsets, 2, PlaybackDirection::PingPongReverse),
        Some(1)
    );
    assert_eq!(
        playback_frame_at(0.95, &offsets, 2, PlaybackDirection::PingPongReverse),
        Some(2)
    );
    assert_eq!(
        playback_frame_at(ping_pong_duration, &offsets, 2, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(reverse_duration, &offsets, 2, PlaybackDirection::PingPongReverse),
        Some(2)
    );
}

#[test]
fn playback_helpers_and_cursor_advance_handle_finite_and_indefinite_clips() {
    let offsets = [0.0, 0.1, 0.3, 0.6];
    assert_eq!(
        playback_frame_at(f32::NAN, &offsets, 0, PlaybackDirection::Forward),
        None
    );
    assert_eq!(
        playback_cycle_duration(&[0.0, 0.2, 0.1], PlaybackDirection::Forward),
        None
    );
    assert_eq!(playback_repeat_duration(&offsets, 0, PlaybackDirection::Forward), None);

    let timing = ClipTiming {
        traversal_duration: 1.0,
        cycle_duration: 1.0,
        playback_duration: Some(1.0),
    };
    let mut time = 0.0;
    let mut playing = true;
    let mut finished = false;
    assert_eq!(
        timing.advance(
            ClipPlaybackCursor {
                time: &mut time,
                speed: 1.0,
                playing: &mut playing,
                finished_pulse: &mut finished,
            },
            0.4
        ),
        PlaybackStep::Updated
    );
    assert!((time - 0.4).abs() < 1e-6);
    assert_eq!(
        timing.advance(
            ClipPlaybackCursor {
                time: &mut time,
                speed: 1.0,
                playing: &mut playing,
                finished_pulse: &mut finished,
            },
            0.7
        ),
        PlaybackStep::Finished
    );
    assert_eq!(time, 1.0);
    assert!(!playing);
    assert!(finished);
}

fn sample_whole_seconds(offsets: &[f32], repeat_count: u32, direction: PlaybackDirection, count: usize) -> Vec<usize> {
    (0..count)
        .map(|time| playback_frame_at(time as f32, offsets, repeat_count, direction).expect("valid playback sample"))
        .collect()
}
