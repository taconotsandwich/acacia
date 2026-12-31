use super::*;

const RATE: u32 = 48_000;

fn options(history_ms: f32) -> AudioOnsetOptions {
    AudioOnsetOptions {
        window_size: 128,
        hop_size: 31,
        history_ms,
        min_interval_ms: 3.0,
        ..Default::default()
    }
}

/// 12.5 ms tone bursts every 50 ms.
fn bursts(frames: usize, start: usize) -> Vec<f32> {
    (start..start + frames)
        .map(|frame| {
            if frame % 2400 < 600 {
                0.5 * (frame as f32 * 0.29).sin()
            } else {
                0.0
            }
        })
        .collect()
}

fn heard(history_ms: f32, frames: usize) -> OnsetAnalyzer {
    let mut analyzer = OnsetAnalyzer::new(&options(history_ms), RATE, None).unwrap();
    analyzer.analyze(&bursts(frames, 0), 1, RATE, 0);
    analyzer
}

fn save(analyzer: &OnsetAnalyzer) -> Vec<u8> {
    let mut bytes = Vec::new();
    assert_eq!(analyzer.write_saved(&mut bytes).unwrap(), bytes.len());
    assert_eq!(analyzer.saved_size().unwrap(), bytes.len());
    bytes
}

fn events(analyzer: &OnsetAnalyzer) -> Vec<AudioOnsetEvent> {
    std::iter::from_fn(|| analyzer.shared.poll()).collect()
}

#[test]
fn a_restored_tap_publishes_and_detects_like_the_saved_one() {
    let mut original = heard(20.0, 9_000);
    assert!(original.shared.read().unwrap().onset_count > 0);
    let bytes = save(&original);
    let mut restored = OnsetAnalyzer::new(&options(20.0), RATE, None).unwrap();
    restored.restore_saved(&bytes).unwrap();
    assert_eq!(save(&restored), bytes);
    assert_eq!(restored.shared.read(), original.shared.read());
    // Events queued before the save are not part of the snapshot.
    events(&original);
    let more = bursts(7_300, 9_000);
    original.analyze(&more, 1, RATE, 9_000);
    restored.analyze(&more, 1, RATE, 9_000);
    let detected = events(&original);
    assert!(!detected.is_empty());
    assert_eq!(events(&restored), detected);
    assert_eq!(restored.shared.read(), original.shared.read());
    assert_eq!(save(&restored), save(&original));
}

#[test]
fn restoring_rejects_a_detector_with_another_history_length() {
    let mut analyzer = heard(20.0, 4_000);
    let bytes = save(&analyzer);
    let other = heard(200.0, 4_000);
    let mut state: State = snapshot::read(analyzer.name(), &bytes).unwrap();
    state.detector = snapshot::read::<State>(other.name(), &save(&other)).unwrap().detector;
    let mut broken = Vec::new();
    snapshot::write(analyzer.name(), state, &mut broken).unwrap();
    assert_eq!(
        analyzer.restore_saved(&broken),
        Err(AudioProcessorSnapshotError::InvalidState)
    );
    assert_eq!(save(&analyzer), bytes);
}
