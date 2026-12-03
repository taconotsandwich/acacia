use super::*;

fn slowing_clock() -> (Arc<DspClock>, BeatClock) {
    let dsp_clock = Arc::new(DspClock::new(48_000));
    let tempo_map = TempoMap::from_segments(vec![TempoSegment::new(4.0, 60.0), TempoSegment::new(0.0, 120.0)]);
    let clock = BeatClock::with_tempo_map(Arc::clone(&dsp_clock), tempo_map);
    (dsp_clock, clock)
}

#[test]
fn the_tempo_changes_where_its_segment_starts() {
    let (dsp_clock, clock) = slowing_clock();
    assert_eq!(clock.bpm(), 120.0);
    dsp_clock.advance(72_000);
    assert_eq!((clock.beat(), clock.bpm()), (3.0, 120.0));
    dsp_clock.advance(24_000);
    assert_eq!((clock.beat(), clock.bpm()), (4.0, 60.0));
    dsp_clock.advance(48_000);
    assert_eq!((clock.beat(), clock.bpm()), (5.0, 60.0));
}

#[test]
fn samples_and_beats_convert_through_every_tempo_segment() {
    let (_, clock) = slowing_clock();
    for (sample, beat) in [(0, 0.0), (36_000, 1.5), (72_000, 3.0), (96_000, 4.0), (120_000, 4.5)] {
        assert_eq!(clock.beat_for_sample(sample), beat, "{sample}");
        assert_eq!(clock.sample_for_beat(beat), sample, "{beat}");
    }
}

#[test]
fn bar_and_beat_in_bar_count_whole_beats_under_the_meter() {
    let dsp_clock = Arc::new(DspClock::new(48_000));
    let mut clock = BeatClock::new(Arc::clone(&dsp_clock));
    assert_eq!((clock.bar(), clock.beat_in_bar()), (1, 0));
    dsp_clock.advance(47_999);
    assert_eq!((clock.bar(), clock.beat_in_bar()), (1, 1));
    dsp_clock.advance(1);
    assert_eq!((clock.bar(), clock.beat_in_bar()), (1, 2));
    dsp_clock.advance(72_000);
    assert_eq!((clock.bar(), clock.beat_in_bar()), (2, 1));
    clock.set_signature(3, 4);
    assert_eq!((clock.bar(), clock.beat_in_bar()), (2, 2));
}

#[test]
fn several_beats_in_one_sample_count_up_to_the_last_one_started() {
    // At one sample per second and 120 BPM, beats 2 and 3 both start at sample 1.
    let dsp_clock = Arc::new(DspClock::new(1));
    let clock = BeatClock::new(Arc::clone(&dsp_clock));
    dsp_clock.advance(1);
    assert_eq!(clock.beat(), 2.0);
    assert_eq!((clock.bar(), clock.beat_in_bar()), (1, 3));
    dsp_clock.advance(1);
    assert_eq!((clock.bar(), clock.beat_in_bar()), (2, 1));
}
