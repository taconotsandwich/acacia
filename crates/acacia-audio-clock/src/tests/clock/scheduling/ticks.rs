use super::*;

#[test]
fn tick_resolution_changes_future_boundaries_without_resetting_the_clock() {
    let (dsp, mut clock) = test_clock();
    assert_eq!(clock.ticks_per_quarter_note(), 480);
    clock.set_ticks_per_quarter_note(24).unwrap();
    dsp.advance(1);
    let absolute = clock.quantize(Quantization::NextTick);
    assert_eq!(absolute, 1_000);
    dsp.advance(499);
    let beat = clock.beat();
    clock.set_ticks_per_quarter_note(48).unwrap();
    assert_eq!(clock.beat(), beat);
    assert_eq!(clock.quantize(Quantization::NextTick), 500);
    dsp.advance(1);
    assert_eq!(clock.quantize(Quantization::NextTick), 1_000);
    clock.set_ticks_per_quarter_note(96).unwrap();
    assert_eq!(clock.quantize(Quantization::NextTick), 750);
    assert_eq!(absolute, 1_000);
    assert!(clock.set_ticks_per_quarter_note(0).is_err());
    assert_eq!(clock.ticks_per_quarter_note(), 96);
}

#[test]
fn tick_resolution_uses_quarter_notes_under_different_meters() {
    for denominator in [2, 4, 8, 16] {
        let dsp = Arc::new(DspClock::new(48_000));
        dsp.advance(123);
        let mut clock = BeatClock::new(dsp.clone());
        clock.set_signature(7, denominator);
        clock.set_ticks_per_quarter_note(24).unwrap();
        dsp.advance(1);
        let period = 1_000 * u64::from(denominator) / 4;
        assert_eq!(clock.quantize(Quantization::NextTick), 123 + period);
        dsp.advance(period - 1);
        assert_eq!(clock.quantize(Quantization::NextTick), 123 + period);
        dsp.advance(1);
        assert_eq!(clock.quantize(Quantization::NextTick), 123 + 2 * period);
    }
}

#[test]
fn tick_resolution_preserves_musical_phase_across_a_tempo_edit() {
    let (dsp, mut clock) = test_clock();
    clock.set_ticks_per_quarter_note(24).unwrap();
    dsp.advance(1);
    let absolute = clock.quantize(Quantization::NextTick);
    dsp.advance(499);
    clock.set_bpm(60.0).unwrap();
    // Half of the first tick elapsed at 120 BPM; its remaining half now takes
    // 1,000 samples. Previously returned absolute deadlines do not move.
    assert_eq!(clock.quantize(Quantization::NextTick), 1_500);
    assert_eq!(absolute, 1_000);
    dsp.advance(1_000);
    assert_eq!(clock.quantize(Quantization::NextTick), 1_500);
    dsp.advance(1);
    assert_eq!(clock.quantize(Quantization::NextTick), 3_500);
}

#[test]
fn tick_resolution_coalesces_subsample_ticks_and_handles_large_clocks() {
    let (dsp, mut clock) = test_clock();
    clock.set_ticks_per_quarter_note(u16::MAX).unwrap();
    for frames in [1, 10_000, 1_000_000] {
        dsp.advance(frames);
        assert_eq!(clock.quantize(Quantization::NextTick), dsp.current_samples());
    }
    clock.set_bpm(1_440_000.0).unwrap();
    dsp.advance(u64::MAX - dsp.current_samples() - 4096);
    assert!(clock.quantize(Quantization::NextTick) >= dsp.current_samples());
}

// Tick 151,111 at 125 per quarter note and 137 BPM is exactly sample
// 25,413,120, but its beat, 1208.888, has no exact f64.
#[test]
fn a_tick_on_an_exact_sample_is_neither_early_nor_skipped() {
    let (dsp, mut clock) = test_clock();
    clock.set_ticks_per_quarter_note(125).unwrap();
    clock.set_bpm(137.0).unwrap();
    assert_eq!(clock.sample_for_beat(151_111.0 / 125.0), 25_413_120);
    dsp.advance(25_413_119);
    assert_eq!(clock.quantize(Quantization::NextTick), 25_413_120);
    dsp.advance(1);
    assert_eq!(clock.quantize(Quantization::NextTick), 25_413_120);
    dsp.advance(1);
    assert_eq!(clock.quantize(Quantization::NextTick), 25_413_288);
}

proptest! {
    #[test]
    fn tick_resolution_keeps_fractional_boundaries_over_long_sequences(
        index in 1u32..1_000_000,
        ticks in 1u16..=9600,
    ) {
        let (dsp, mut clock) = test_clock();
        clock.set_ticks_per_quarter_note(ticks).unwrap();
        clock.set_bpm(137.0).unwrap();
        let at = (f64::from(index) * 48_000.0 * 60.0 / (137.0 * f64::from(ticks))).floor() as u64;
        dsp.advance(at);
        prop_assert_eq!(clock.quantize(Quantization::NextTick), at);
    }
}
