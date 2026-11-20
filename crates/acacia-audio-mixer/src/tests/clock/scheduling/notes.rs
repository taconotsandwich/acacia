use super::*;
use crate::clock::{TempoMap, TempoSegment};

#[test]
fn note_grids_include_the_boundary_and_move_after_it() {
    use Quantization::*;
    for (quantization, frames) in [
        (NextWholeNote, 96_000),
        (NextHalfNote, 48_000),
        (NextQuarterNote, 24_000),
        (NextEighthNote, 12_000),
        (NextSixteenthNote, 6_000),
        (NextThirtySecondNote, 3_000),
        (NextDottedWholeNote, 144_000),
        (NextDottedHalfNote, 72_000),
        (NextDottedQuarterNote, 36_000),
        (NextDottedEighthNote, 18_000),
        (NextDottedSixteenthNote, 9_000),
        (NextDottedThirtySecondNote, 4_500),
        (NextWholeNoteTriplet, 64_000),
        (NextHalfNoteTriplet, 32_000),
        (NextQuarterNoteTriplet, 16_000),
        (NextEighthNoteTriplet, 8_000),
        (NextSixteenthNoteTriplet, 4_000),
        (NextThirtySecondNoteTriplet, 2_000),
        (NextTick, 50),
    ] {
        let (dsp, clock) = test_clock();
        dsp.advance(frames - 1);
        assert_eq!(clock.quantize(quantization), frames, "{quantization:?}");
        dsp.advance(1);
        assert_eq!(clock.quantize(quantization), frames, "{quantization:?}");
        dsp.advance(1);
        assert_eq!(clock.quantize(quantization), frames * 2, "{quantization:?}");
    }
}

#[test]
fn note_values_use_the_signature_denominator_and_clock_origin() {
    let dsp = Arc::new(DspClock::new(48_000));
    dsp.advance(123);
    let mut clock = BeatClock::new(dsp.clone());
    clock.set_signature(7, 8);
    dsp.advance(1);
    assert_eq!(clock.quantize(Quantization::NextQuarterNote), 48_123);
    assert_eq!(clock.quantize(Quantization::NextDottedQuarterNote), 72_123);
    assert_eq!(clock.quantize(Quantization::NextQuarterNoteTriplet), 32_123);
    assert_eq!(clock.quantize(Quantization::NextTick), 223);
    assert_eq!(clock.quantize(Quantization::NextBeat), 24_123);
    assert_eq!(clock.quantize(Quantization::NextBar), 168_123);
}

#[test]
fn note_grid_crosses_a_tempo_change_without_resetting_its_phase() {
    let dsp = Arc::new(DspClock::new(48_000));
    let clock = BeatClock::with_tempo_map(
        dsp.clone(),
        TempoMap::from_segments(vec![
            TempoSegment::new(0.0, 137.0),
            TempoSegment::new(3.25, 61.0),
        ]),
    );
    let transition = (3.25_f64 * 48_000.0 * 60.0 / 137.0).floor() as u64;
    let expected =
        (3.25_f64 * 48_000.0 * 60.0 / 137.0 + 0.5 * 48_000.0 * 60.0 / 61.0).floor() as u64;
    dsp.advance(transition + 1);
    assert_eq!(clock.quantize(Quantization::NextDottedEighthNote), expected);
    dsp.advance(expected - dsp.current_samples());
    assert_eq!(clock.quantize(Quantization::NextDottedEighthNote), expected);
}

#[test]
fn tiny_grids_at_large_clock_values_still_make_forward_progress() {
    let (dsp, mut clock) = test_clock();
    clock.set_bpm(1_440_000.0).unwrap();
    dsp.advance(u64::MAX - 4096);
    for quantization in [
        Quantization::NextTick,
        Quantization::NextThirtySecondNoteTriplet,
    ] {
        assert!(clock.quantize(quantization) >= dsp.current_samples());
    }
}

proptest! {
    #[test]
    fn fractional_triplet_boundaries_never_skip_the_current_grid_line(index in 1u32..100_000) {
        let (dsp, mut clock) = test_clock();
        clock.set_bpm(137.0).unwrap();
        let at = (f64::from(index) * 48_000.0 * 60.0 / (137.0 * 3.0)).floor() as u64;
        dsp.advance(at);
        prop_assert_eq!(clock.quantize(Quantization::NextEighthNoteTriplet), at);
    }
}
