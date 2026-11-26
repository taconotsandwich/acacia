use crate::clock::BeatClock;
use std::sync::Arc;

use proptest::prelude::*;

use super::*;
use crate::clock::DspClock;

mod notes;
mod subdivisions;
mod subscriptions;
mod ticks;

fn test_clock() -> (Arc<DspClock>, BeatClock) {
    let dsp_clock = Arc::new(DspClock::new(48_000));
    let beat_clock = BeatClock::new(Arc::clone(&dsp_clock));
    (dsp_clock, beat_clock)
}

#[test]
fn next_bar_is_inclusive_and_uses_the_exact_grid_sample() {
    let (dsp_clock, clock) = test_clock();
    dsp_clock.advance(1);
    assert_eq!(clock.quantize(Quantization::NextBar), 96_000);

    let (dsp_clock, clock) = test_clock();
    dsp_clock.advance(96_000);
    assert_eq!(clock.quantize(Quantization::NextBar), 96_000);
}

#[test]
fn beat_multiples_are_anchored_at_beats_divisible_by_the_multiple() {
    let (dsp_clock, clock) = test_clock();
    dsp_clock.advance(24_001);
    assert_eq!(clock.quantize(Quantization::NextBeatMultiple(3)), 72_000);

    let (dsp_clock, clock) = test_clock();
    dsp_clock.advance(72_000);
    assert_eq!(clock.quantize(Quantization::NextBeatMultiple(3)), 72_000);
}

#[test]
fn tracker_reports_every_crossed_beat_once_with_exact_samples() {
    let (dsp_clock, clock) = test_clock();
    let mut tracker = BeatTracker::new();
    assert!(tracker.poll(&clock).next().is_none());
    dsp_clock.advance(60_000);

    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![
            BeatNotice::Beat {
                beat: 1.0,
                bar: 1,
                beat_in_bar: 1,
                dsp_sample: 24_000,
            },
            BeatNotice::Beat {
                beat: 2.0,
                bar: 1,
                beat_in_bar: 2,
                dsp_sample: 48_000,
            },
        ]
    );
    assert!(tracker.poll(&clock).next().is_none());
}

#[test]
fn tracker_observes_a_floored_fractional_sample_boundary() {
    let (dsp_clock, mut clock) = test_clock();
    clock.set_bpm(137.0).unwrap();
    let mut tracker = BeatTracker::new();
    let boundary = clock.sample_for_beat(1.0);
    assert_eq!(boundary, 21_021);
    dsp_clock.advance(boundary);

    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![BeatNotice::Beat {
            beat: 1.0,
            bar: 1,
            beat_in_bar: 1,
            dsp_sample: boundary,
        }]
    );
}

#[test]
fn tracker_orders_a_bar_notice_at_the_crossed_boundary() {
    let (dsp_clock, clock) = test_clock();
    let mut tracker = BeatTracker::new();
    dsp_clock.advance(120_000);

    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![
            BeatNotice::Beat {
                beat: 1.0,
                bar: 1,
                beat_in_bar: 1,
                dsp_sample: 24_000,
            },
            BeatNotice::Beat {
                beat: 2.0,
                bar: 1,
                beat_in_bar: 2,
                dsp_sample: 48_000,
            },
            BeatNotice::Beat {
                beat: 3.0,
                bar: 1,
                beat_in_bar: 3,
                dsp_sample: 72_000,
            },
            BeatNotice::Beat {
                beat: 4.0,
                bar: 2,
                beat_in_bar: 0,
                dsp_sample: 96_000,
            },
            BeatNotice::Bar {
                bar: 2,
                dsp_sample: 96_000,
            },
            BeatNotice::Beat {
                beat: 5.0,
                bar: 2,
                beat_in_bar: 1,
                dsp_sample: 120_000,
            },
        ]
    );
    assert!(tracker.poll(&clock).next().is_none());
}

#[test]
fn seven_eight_bar_notice_uses_the_seventh_eighth_note_sample() {
    let (dsp_clock, mut clock) = test_clock();
    clock.set_bpm(140.0).unwrap();
    clock.set_signature(7, 8);
    dsp_clock.advance(144_000);
    let mut tracker = BeatTracker::new();
    let notices = tracker.poll(&clock).collect::<Vec<_>>();

    assert_eq!(
        notices.last(),
        Some(&BeatNotice::Bar {
            bar: 2,
            dsp_sample: 144_000,
        })
    );
}

#[test]
fn signature_change_does_not_hide_the_next_bar_boundary() {
    let (dsp_clock, mut clock) = test_clock();
    let mut tracker = BeatTracker::new();
    dsp_clock.advance(96_000);
    let _ = tracker.poll(&clock).count();

    clock.set_signature(7, 8);
    dsp_clock.advance(72_000);
    let notices = tracker.poll(&clock).collect::<Vec<_>>();

    assert_eq!(
        notices.last(),
        Some(&BeatNotice::Bar {
            bar: 2,
            dsp_sample: 168_000,
        })
    );
}

proptest! {
    #[test]
    fn quantization_never_returns_a_sample_before_now(
        sample in 0u64..10_000_000,
        multiple in 1u8..=32,
    ) {
        let (dsp_clock, clock) = test_clock();
        dsp_clock.advance(sample);
        let quantizations = [
            Quantization::Immediate,
            Quantization::NextBeat,
            Quantization::NextHalfBeat,
            Quantization::NextBar,
            Quantization::NextBeatMultiple(multiple),
        ];

        for quantization in quantizations {
            prop_assert!(clock.quantize(quantization) >= sample);
        }
    }
}
