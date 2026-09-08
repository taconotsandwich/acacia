use super::*;

/// Thirty frames a second, starting where the container's own clock does.
fn timeline() -> FrameTimeline {
    FrameTimeline::new(30.0, 0.0)
}

fn place(line: &mut FrameTimeline, stamps: &[Option<f64>]) -> Vec<f64> {
    stamps
        .iter()
        .map(|pts| line.place(*pts, None).pts)
        .collect()
}

/// Subtracting an origin is exact in decimal and not in binary, so a sequence
/// is compared to the microsecond -- finer than any container states, coarser
/// than the representation error.
fn close(placed: &[f64], expected: &[f64]) {
    assert_eq!(placed.len(), expected.len(), "{placed:?} vs {expected:?}");
    for (index, (got, want)) in placed.iter().zip(expected).enumerate() {
        assert!(
            (got - want).abs() < 1e-6,
            "frame {index}: {placed:?} is not {expected:?}"
        );
    }
}

/// The ordinary case, and the one every other test is a deviation from.
#[test]
fn a_well_timed_stream_is_passed_through_unchanged() {
    let mut line = timeline();
    let placed = place(&mut line, &[Some(0.0), Some(0.04), Some(0.08)]);
    close(&placed, &[0.0, 0.04, 0.08]);
}

/// A track that begins ten seconds into the container presents its first frame
/// at zero, because the clock a player runs starts when the picture does.
#[test]
fn a_track_that_starts_late_still_presents_from_zero() {
    let mut line = FrameTimeline::new(30.0, 10.0);
    let placed = place(&mut line, &[Some(10.0), Some(10.04), Some(10.08)]);
    close(&placed, &[0.0, 0.04, 0.08]);
}

/// And the offset comes back on the way out, so a seek asks the container for
/// a time in the container's own origin.
#[test]
fn seeking_asks_the_container_in_its_own_origin() {
    let line = FrameTimeline::new(30.0, 10.0);
    assert_eq!(line.container_time(0.0), 10.0);
    assert_eq!(line.container_time(2.5), 12.5);
}

/// A negative first timestamp is a container whose advertised origin is later
/// than its own first frame -- audio priming and edit lists both produce it.
/// The frame is still the start of the picture, so it presents at zero rather
/// than before the clip it belongs to.
#[test]
fn a_negative_start_is_pulled_up_to_zero() {
    let mut line = timeline();
    let placed = place(&mut line, &[Some(-0.02), Some(0.02), Some(0.06)]);
    close(&placed, &[0.0, 0.02, 0.06]);
}

/// A container that times nothing at all still produces a sequence a clock can
/// follow, at the nominal rate.
#[test]
fn frames_with_no_timestamps_are_placed_at_the_nominal_rate() {
    let mut line = timeline();
    let placed = place(&mut line, &[None, None, None]);
    for (index, pts) in placed.iter().enumerate() {
        let expected = index as f64 / 30.0;
        assert!(
            (pts - expected).abs() < 1e-9,
            "frame {index} landed at {pts}, not {expected}"
        );
    }
}

/// One missing timestamp inside a timed stream walks forward from the frame
/// before it rather than restarting the count, which is what keeps a single
/// dropped stamp from rewinding the picture.
#[test]
fn a_missing_timestamp_walks_on_from_the_frame_before_it() {
    let mut line = timeline();
    let placed = place(&mut line, &[Some(1.0), None, Some(1.1)]);
    assert!((placed[1] - (1.0 + 1.0 / 30.0)).abs() < 1e-9, "{placed:?}");
    assert_eq!(placed[2], 1.1);
}

/// A stream spliced from two sources steps backwards in the middle. Forwarding
/// that unchanged makes the presenter seek at every discontinuity, so the
/// sequence keeps walking forward instead.
#[test]
fn a_backwards_jump_keeps_walking_forward() {
    let mut line = timeline();
    let placed = place(&mut line, &[Some(5.0), Some(5.04), Some(0.0), Some(0.04)]);
    assert_eq!(placed[0], 5.0);
    assert_eq!(placed[1], 5.04);
    for pair in placed.windows(2) {
        assert!(pair[1] > pair[0], "{placed:?} does not advance");
    }
}

/// Two frames stamped identically are the same case: one of them has to be
/// shown after the other or neither is ever shown.
#[test]
fn a_repeated_timestamp_advances_too() {
    let mut line = timeline();
    let placed = place(&mut line, &[Some(2.0), Some(2.0)]);
    assert!(placed[1] > placed[0], "{placed:?}");
}

/// Variable frame rate: each frame keeps the duration its packet stated, which
/// is the whole point of carrying the duration alongside the timestamp rather
/// than deriving it from the nominal rate.
#[test]
fn stated_durations_survive_a_variable_frame_rate() {
    let mut line = timeline();
    let stated = [0.5, 0.25, 0.125];
    for (index, duration) in stated.iter().enumerate() {
        let placed = line.place(Some(index as f64), Some(*duration));
        assert_eq!(placed.duration, *duration);
    }
}

/// A duration the container did not state, stated as zero, or stated as
/// nonsense all reach the same answer: a frame is shown for the nominal time
/// rather than for no time or forever.
#[test]
fn an_unusable_duration_becomes_the_nominal_one() {
    let mut line = timeline();
    let nominal = line.nominal_duration();
    for stated in [
        None,
        Some(0.0),
        Some(-1.0),
        Some(f64::NAN),
        Some(f64::INFINITY),
    ] {
        let placed = line.place(Some(0.0), stated);
        assert_eq!(placed.duration, nominal, "{stated:?}");
    }
}

/// A rate the container states as zero or nonsense would divide every fallback
/// here by zero, so it is refused in favour of the engine's own.
#[test]
fn an_unusable_frame_rate_falls_back_to_the_engines_own() {
    let fallback = f64::from(FrameTimeline::FALLBACK_FRAME_RATE).recip();
    for rate in [0.0, -30.0, f32::NAN, f32::INFINITY] {
        assert_eq!(FrameTimeline::new(rate, 0.0).nominal_duration(), fallback);
    }
}

/// After a seek the two fallbacks count from where the clip now is, not from
/// where it started -- otherwise a seek into an untimed stream reports the
/// frames it lands on as the first frames of the clip.
#[test]
fn a_seek_restarts_the_sequence_at_the_requested_time() {
    let mut line = timeline();
    place(&mut line, &[Some(0.0), Some(0.04), Some(0.08)]);
    line.reset_to(2.0);
    let placed = line.place(None, None);
    assert!((placed.pts - 2.0).abs() < 1e-9, "{placed:?}");
}

/// And a timed stream after a seek is taken at its word, since the landing
/// point is exactly what the caller asked about.
#[test]
fn a_seek_does_not_renormalize_the_origin() {
    let mut line = FrameTimeline::new(30.0, 10.0);
    line.reset_to(2.0);
    close(&[line.place(Some(12.0), None).pts], &[2.0]);
}

/// Length is measured in the same space as the timestamps, or a seek clamps
/// against a number no frame ever reaches.
#[test]
fn the_clip_is_as_long_as_it_plays() {
    let line = FrameTimeline::new(30.0, 10.0);
    close(&[line.track_duration(30.0)], &[20.0]);
    // A container that states less than its own origin is stating something
    // impossible; a negative length is worse than a zero one.
    assert_eq!(line.track_duration(5.0), 0.0);
    assert_eq!(line.track_duration(f64::NAN), 0.0);
}
