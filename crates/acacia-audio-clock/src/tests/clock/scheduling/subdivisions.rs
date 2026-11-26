use std::collections::HashSet;

use super::*;

fn subdivision(division: u8, index: u32, bar: u32, beat: f64, dsp_sample: u64) -> BeatNotice {
    BeatNotice::Subdivision {
        quantization: Quantization::NextNoteDivision(division),
        index,
        bar,
        beat,
        dsp_sample,
    }
}

fn beat(beat: f64, bar: u32, beat_in_bar: u8, dsp_sample: u64) -> BeatNotice {
    BeatNotice::Beat {
        beat,
        bar,
        beat_in_bar,
        dsp_sample,
    }
}

#[test]
fn eighths_report_every_grid_line_once_with_exact_samples() {
    let (dsp_clock, mut clock) = test_clock();
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(8))
        .unwrap();
    let mut tracker = BeatTracker::new();
    assert!(tracker.poll(&clock).next().is_none());
    dsp_clock.advance(60_000);

    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![
            subdivision(8, 1, 1, 0.5, 12_000),
            beat(1.0, 1, 1, 24_000),
            subdivision(8, 2, 1, 1.0, 24_000),
            subdivision(8, 3, 1, 1.5, 36_000),
            beat(2.0, 1, 2, 48_000),
            subdivision(8, 4, 1, 2.0, 48_000),
            subdivision(8, 5, 1, 2.5, 60_000),
        ]
    );
    assert!(tracker.poll(&clock).next().is_none());
}

#[test]
fn the_grid_restarts_at_the_bar_line_after_the_bar_notice() {
    let (dsp_clock, mut clock) = test_clock();
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(16))
        .unwrap();
    let mut tracker = BeatTracker::new();
    dsp_clock.advance(102_000);
    let notices = tracker.poll(&clock).collect::<Vec<_>>();

    assert_eq!(notices.len(), 22, "4 beats, 1 bar, 15 lines, then 2 lines");
    assert_eq!(notices[17], subdivision(16, 15, 1, 3.75, 90_000));
    assert_eq!(
        &notices[18..],
        &[
            beat(4.0, 2, 0, 96_000),
            BeatNotice::Bar {
                bar: 2,
                dsp_sample: 96_000,
            },
            subdivision(16, 0, 2, 4.0, 96_000),
            subdivision(16, 1, 2, 4.25, 102_000),
        ]
    );
}

#[test]
fn divisions_report_in_ascending_order_on_a_shared_line() {
    let (dsp_clock, mut clock) = test_clock();
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(16))
        .unwrap();
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(8))
        .unwrap();
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(16))
        .unwrap();
    assert_eq!(
        clock.subdivisions(),
        [
            Quantization::NextNoteDivision(8),
            Quantization::NextNoteDivision(16)
        ]
    );
    let mut tracker = BeatTracker::new();
    dsp_clock.advance(12_000);

    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![
            subdivision(16, 1, 1, 0.25, 6_000),
            subdivision(8, 1, 1, 0.5, 12_000),
            subdivision(16, 2, 1, 0.5, 12_000),
        ]
    );

    clock.unsubscribe_subdivision(Quantization::NextNoteDivision(8));
    clock.unsubscribe_subdivision(Quantization::NextNoteDivision(3));
    assert_eq!(clock.subdivisions(), [Quantization::NextNoteDivision(16)]);
    dsp_clock.advance(12_000);
    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![
            subdivision(16, 3, 1, 0.75, 18_000),
            beat(1.0, 1, 1, 24_000),
            subdivision(16, 4, 1, 1.0, 24_000),
        ]
    );
}

#[test]
fn a_subscription_made_later_reports_only_the_lines_that_follow() {
    let (dsp_clock, mut clock) = test_clock();
    let mut tracker = BeatTracker::new();
    dsp_clock.advance(60_000);
    assert_eq!(tracker.poll(&clock).count(), 2);

    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(8))
        .unwrap();
    dsp_clock.advance(12_000);
    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![beat(3.0, 1, 3, 72_000), subdivision(8, 6, 1, 3.0, 72_000)]
    );
}

#[test]
fn the_origin_is_not_a_grid_line() {
    let dsp_clock = Arc::new(DspClock::new(48_000));
    dsp_clock.advance(1_000);
    let mut clock = BeatClock::new(Arc::clone(&dsp_clock));
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(8))
        .unwrap();
    let mut tracker = BeatTracker::new();
    dsp_clock.advance(12_000);

    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![subdivision(8, 1, 1, 0.5, 13_000)]
    );
}

#[test]
fn seven_eight_sixteenths_and_quarters_follow_the_eighth_note_beat() {
    let (dsp_clock, mut clock) = test_clock();
    clock.set_bpm(140.0).unwrap();
    clock.set_signature(7, 8);
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(4))
        .unwrap();
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(16))
        .unwrap();
    let mut tracker = BeatTracker::new();
    let half = clock.sample_for_beat(0.5);
    assert_eq!(half, 10_285);
    dsp_clock.advance(half);
    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![subdivision(16, 1, 1, 0.5, half)]
    );

    dsp_clock.advance(144_000 - half);
    let notices = tracker.poll(&clock).collect::<Vec<_>>();
    assert_eq!(
        &notices[notices.len() - 3..],
        &[
            beat(7.0, 2, 0, 144_000),
            BeatNotice::Bar {
                bar: 2,
                dsp_sample: 144_000,
            },
            subdivision(16, 0, 2, 7.0, 144_000),
        ]
    );
    let quarters: Vec<_> = notices
        .iter()
        .filter(|notice| {
            matches!(
                notice,
                BeatNotice::Subdivision {
                    quantization: Quantization::NextNoteDivision(4),
                    ..
                }
            )
        })
        .copied()
        .collect();
    assert_eq!(
        quarters,
        vec![
            subdivision(4, 1, 1, 2.0, 41_142),
            subdivision(4, 2, 1, 4.0, 82_285),
            subdivision(4, 3, 1, 6.0, 123_428),
        ],
        "a bar of seven eighths holds three whole quarters and a half"
    );
    dsp_clock.advance(clock.sample_for_beat(8.0) - dsp_clock.current_samples());
    let quarters: Vec<_> = tracker
        .poll(&clock)
        .filter(|notice| {
            matches!(
                notice,
                BeatNotice::Subdivision {
                    quantization: Quantization::NextNoteDivision(4),
                    ..
                }
            )
        })
        .collect();
    assert_eq!(
        quarters,
        [subdivision(4, 0, 2, 8.0, clock.sample_for_beat(8.0))]
    );
}

#[test]
fn triplet_lines_share_the_samples_of_the_beats_they_meet() {
    let (dsp_clock, mut clock) = test_clock();
    clock
        .subscribe_subdivision(Quantization::NextNoteDivision(12))
        .unwrap();
    let mut tracker = BeatTracker::new();
    dsp_clock.advance(24_000);

    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        vec![
            subdivision(12, 1, 1, 4.0 / 12.0, clock.sample_for_beat(4.0 / 12.0)),
            subdivision(12, 2, 1, 8.0 / 12.0, clock.sample_for_beat(8.0 / 12.0)),
            beat(1.0, 1, 1, 24_000),
            subdivision(12, 3, 1, 1.0, 24_000),
        ]
    );
}

proptest! {
    #[test]
    fn lines_are_reported_once_in_order_and_inside_their_polls(
        beats_per_bar in 1u8..=12,
        beat_unit in prop::sample::select(vec![1u8, 2, 4, 8, 16]),
        division in 1u8..=32,
        bpm in 40.0f64..=240.0,
        steps in prop::collection::vec(1u64..=30_000, 1..=12),
    ) {
        let (dsp_clock, mut clock) = test_clock();
        clock.set_bpm(bpm).unwrap();
        clock.set_signature(beats_per_bar, beat_unit);
        clock.subscribe_subdivision(Quantization::NextNoteDivision(division)).unwrap();
        let mut tracker = BeatTracker::new();
        let mut seen = HashSet::new();
        let mut previous = 0;
        for step in steps {
            dsp_clock.advance(step);
            let now = dsp_clock.current_samples();
            let mut last_sample = previous;
            for notice in tracker.poll(&clock) {
                let sample = notice.dsp_sample();
                prop_assert!(sample > previous && sample <= now);
                prop_assert!(sample >= last_sample);
                last_sample = sample;
                if let BeatNotice::Subdivision {
                    quantization: reported,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                } = notice
                {
                    prop_assert_eq!(reported, Quantization::NextNoteDivision(division));
                    prop_assert!(
                        u64::from(index) * u64::from(beat_unit)
                            < u64::from(beats_per_bar) * u64::from(division)
                    );
                    prop_assert!(seen.insert((bar, index)));
                    prop_assert_eq!(clock.sample_for_beat(beat), dsp_sample);
                }
            }
            previous = now;
        }
    }
}
