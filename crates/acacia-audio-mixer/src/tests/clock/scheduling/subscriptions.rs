use super::*;

#[test]
fn subscriptions_named_grids_match_quantization_across_odd_meter_bars() {
    use Quantization::*;
    let grids = [
        NextBeat,
        NextHalfBeat,
        NextBar,
        NextBeatMultiple(3),
        NextWholeNote,
        NextHalfNote,
        NextQuarterNote,
        NextEighthNote,
        NextSixteenthNote,
        NextThirtySecondNote,
        NextDottedWholeNote,
        NextDottedHalfNote,
        NextDottedQuarterNote,
        NextDottedEighthNote,
        NextDottedSixteenthNote,
        NextDottedThirtySecondNote,
        NextWholeNoteTriplet,
        NextHalfNoteTriplet,
        NextQuarterNoteTriplet,
        NextEighthNoteTriplet,
        NextSixteenthNoteTriplet,
        NextThirtySecondNoteTriplet,
        NextTick,
        NextNoteDivision(5),
    ];
    for grid in grids {
        let (dsp, _) = test_clock();
        dsp.advance(123);
        let mut clock = BeatClock::new(dsp.clone());
        clock.set_bpm(137.0).unwrap();
        clock.set_signature(7, 8);
        clock.subscribe_subdivision(grid).unwrap();
        let mut tracker = BeatTracker::new();
        assert_eq!(tracker.poll(&clock).count(), 0);
        for _ in 0..32 {
            dsp.advance(1);
            let expected = clock.quantize(grid);
            dsp.advance(expected - dsp.current_samples());
            let notices: Vec<_> = tracker
                .poll(&clock)
                .filter(|notice| {
                    matches!(notice,
                        BeatNotice::Subdivision { quantization, .. } if *quantization == grid
                    )
                })
                .collect();
            assert_eq!(notices.len(), 1, "{grid:?}: {notices:?}");
            assert_eq!(notices[0].dsp_sample(), expected, "{grid:?}");
            assert_eq!(clock.quantize(grid), expected);
        }
        assert_eq!(tracker.dropped_notices(), 0);
    }
}

#[test]
fn subscriptions_follow_tick_resolution_tempo_and_meter_edits_without_replaying_samples() {
    let (dsp, mut clock) = test_clock();
    clock.subscribe_subdivision(Quantization::NextTick).unwrap();
    let mut tracker = BeatTracker::new();
    dsp.advance(100);
    let samples: Vec<_> = tracker
        .poll(&clock)
        .map(|notice| notice.dsp_sample())
        .collect();
    assert_eq!(samples, [50, 100]);
    clock.set_ticks_per_quarter_note(240).unwrap();
    clock.set_bpm(60.0).unwrap();
    clock.set_signature(7, 8);
    assert_eq!(tracker.poll(&clock).count(), 0);
    dsp.advance(300);
    assert_eq!(
        tracker.poll(&clock).collect::<Vec<_>>(),
        [BeatNotice::Subdivision {
            quantization: Quantization::NextTick,
            index: 1,
            bar: 1,
            beat: 1.0 / 120.0,
            dsp_sample: 300,
        }]
    );
    clock.unsubscribe_subdivision(Quantization::NextTick);
    dsp.advance(400);
    assert_eq!(tracker.poll(&clock).count(), 0);
    clock.subscribe_subdivision(Quantization::NextTick).unwrap();
    dsp.advance(400);
    assert_eq!(
        tracker
            .poll(&clock)
            .map(|notice| notice.dsp_sample())
            .collect::<Vec<_>>(),
        [1_100]
    );
}

#[test]
fn subscriptions_keep_latest_notices_and_report_exact_catchup_loss() {
    let (dsp, mut clock) = test_clock();
    clock.subscribe_subdivision(Quantization::NextTick).unwrap();
    let mut tracker = BeatTracker::new();
    dsp.advance(240_000);
    let notices: Vec<_> = tracker.poll(&clock).collect();
    assert_eq!(notices.len(), 4096);
    assert_eq!(tracker.dropped_notices(), 4_800 + 10 + 2 - 4096);
    assert!(
        notices
            .windows(2)
            .all(|pair| pair[0].dsp_sample() <= pair[1].dsp_sample())
    );
    assert_eq!(notices.last().unwrap().dsp_sample(), 240_000);
    assert_eq!(tracker.poll(&clock).count(), 0);
    dsp.advance(50);
    assert_eq!(tracker.poll(&clock).count(), 1);
    assert_eq!(tracker.dropped_notices(), 716);
}

#[test]
fn subscriptions_saturated_and_dense_clocks_have_bounded_catchup_and_saturating_loss_counts() {
    let (dsp, mut clock) = test_clock();
    clock.set_ticks_per_quarter_note(u16::MAX).unwrap();
    clock.set_bpm(1_440_000.0).unwrap();
    for grid in [
        Quantization::NextTick,
        Quantization::NextNoteDivision(255),
        Quantization::NextHalfBeat,
    ] {
        clock.subscribe_subdivision(grid).unwrap();
    }
    let mut tracker = BeatTracker::new();
    dsp.advance(u64::MAX);
    let notices: Vec<_> = tracker.poll(&clock).collect();
    assert_eq!(notices.len(), 4096);
    assert_eq!(tracker.dropped_notices(), u64::MAX);
    assert!(
        notices
            .windows(2)
            .all(|pair| pair[0].dsp_sample() <= pair[1].dsp_sample())
    );
    assert_eq!(tracker.poll(&clock).count(), 0);
}

#[test]
fn subscriptions_reject_empty_grids_without_mutating_the_current_set() {
    let (_, mut clock) = test_clock();
    clock
        .subscribe_subdivision(Quantization::NextDottedEighthNote)
        .unwrap();
    for invalid in [
        Quantization::Immediate,
        Quantization::NextBeatMultiple(0),
        Quantization::NextNoteDivision(0),
    ] {
        assert!(clock.subscribe_subdivision(invalid).is_err());
    }
    clock
        .subscribe_subdivision(Quantization::NextDottedEighthNote)
        .unwrap();
    assert_eq!(clock.subdivisions(), [Quantization::NextDottedEighthNote]);
}

proptest! {
    #[test]
    fn subscriptions_poll_partition_does_not_change_musical_timestamps(
        signature in 1u8..=12,
        division in 1u8..=255,
        bpm in 40.0f64..240.0,
        steps in prop::collection::vec(1u64..20_000, 1..10),
    ) {
        let (dsp, mut clock) = test_clock();
        clock.set_bpm(bpm).unwrap();
        clock.set_signature(signature, 8);
        clock.subscribe_subdivision(Quantization::NextNoteDivision(division)).unwrap();
        clock.subscribe_subdivision(Quantization::NextDottedEighthNote).unwrap();
        let mut tracker = BeatTracker::new();
        let mut partitioned = Vec::new();
        for step in steps {
            dsp.advance(step);
            partitioned.extend(tracker.poll(&clock));
        }
        let mut single = BeatTracker::new();
        prop_assert_eq!(partitioned, single.poll(&clock).collect::<Vec<_>>());
        prop_assert_eq!(single.dropped_notices(), 0);
    }
}
