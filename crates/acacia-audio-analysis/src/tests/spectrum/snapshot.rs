use super::*;

#[test]
fn analyzer_snapshot_rejects_invalid_window_cursors_buffers_and_publications() {
    let mut analyzer = SpectrumAnalyzer::new(&AudioSpectrumOptions::default(), 48000, None).unwrap();
    analyzer.analyze(&[0.25; 2201], 1, 48000, 19);
    let mut original = Vec::new();
    analyzer.write_saved(&mut original).unwrap();
    for fault in 0..6 {
        let mut state: State = snapshot::read(analyzer.name(), &original).unwrap();
        match fault {
            0 => state.window.head = state.window.ring.len(),
            1 => state.window.since_hop = analyzer.hop,
            2 => {
                state.window.ring.pop();
            }
            3 => state.window.magnitudes[0] = f32::NAN,
            4 => state.window.sequence |= 1,
            _ => state.rms = f32::INFINITY.to_bits(),
        }
        let mut broken = Vec::new();
        snapshot::write(analyzer.name(), state, &mut broken).unwrap();
        assert_eq!(
            analyzer.restore_saved(&broken),
            Err(AudioProcessorSnapshotError::InvalidState)
        );
        let mut unchanged = Vec::new();
        analyzer.write_saved(&mut unchanged).unwrap();
        assert_eq!(unchanged, original);
    }
}

#[test]
fn analyzer_snapshot_rejects_a_tap_prepared_at_another_rate() {
    let options = AudioSpectrumOptions::default();
    let mut source = SpectrumAnalyzer::new(&options, 48000, None).unwrap();
    source.analyze(&[0.25; 2201], 1, 48000, 19);
    let mut bytes = Vec::new();
    source.write_saved(&mut bytes).unwrap();
    // Same options and window shape, prepared for 44.1 kHz.
    let mut analyzer = SpectrumAnalyzer::new(&options, 44100, None).unwrap();
    let mut before = Vec::new();
    analyzer.write_saved(&mut before).unwrap();
    assert_eq!(
        analyzer.restore_saved(&bytes),
        Err(AudioProcessorSnapshotError::InvalidState)
    );
    let mut after = Vec::new();
    analyzer.write_saved(&mut after).unwrap();
    assert_eq!(after, before);
}
