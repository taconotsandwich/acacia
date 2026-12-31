use super::*;
use acacia_audio_core::AudioSpeakerLayout;

const RATE: u32 = 48_000;

fn signal(frames: usize, channels: usize, start: usize) -> Vec<f32> {
    (0..frames * channels)
        .map(|index| {
            let frame = start + index / channels;
            (frame as f32 * 0.071 + (index % channels) as f32).sin() * 0.4
        })
        .collect()
}

/// A stereo tap at `rate` that has heard `frames` frames.
fn heard(rate: u32, frames: usize) -> LoudnessAnalyzer {
    let mut analyzer = LoudnessAnalyzer::new(rate, &AudioSpeakerLayout::stereo(), None).unwrap();
    analyzer.analyze(&signal(frames, 2, 0), 2, rate, 0);
    analyzer
}

fn save(analyzer: &LoudnessAnalyzer) -> Vec<u8> {
    let mut bytes = Vec::new();
    assert_eq!(analyzer.write_saved(&mut bytes).unwrap(), bytes.len());
    assert_eq!(analyzer.saved_size().unwrap(), bytes.len());
    bytes
}

/// Restoring `bytes` after `change` fails and leaves the tap as it was.
#[track_caller]
fn assert_rejected(analyzer: &mut LoudnessAnalyzer, bytes: &[u8], change: impl FnOnce(&mut State)) {
    let mut state: State = snapshot::read(analyzer.name(), bytes).unwrap();
    change(&mut state);
    let mut broken = Vec::new();
    snapshot::write(analyzer.name(), state, &mut broken).unwrap();
    assert_eq!(
        analyzer.restore_saved(&broken),
        Err(AudioProcessorSnapshotError::InvalidState)
    );
    assert_eq!(save(analyzer), bytes);
}

#[test]
fn a_restored_tap_measures_on_exactly_like_the_saved_one() {
    // 3.5 s and part of a block: the windows, histograms, filters, peak
    // histories and the block in progress all hold state.
    let mut original = heard(RATE, 168_017);
    let bytes = save(&original);
    let mut restored = LoudnessAnalyzer::new(RATE, &AudioSpeakerLayout::stereo(), None).unwrap();
    restored.restore_saved(&bytes).unwrap();
    assert_eq!(save(&restored), bytes);
    assert_eq!(restored.shared.read(), original.shared.read());
    let more = signal(9_601, 2, 168_017);
    original.analyze(&more, 2, RATE, 168_017);
    restored.analyze(&more, 2, RATE, 168_017);
    let mut expected = AudioLoudnessHistogram::default();
    let mut actual = AudioLoudnessHistogram::default();
    assert!(original.shared.read_histogram(&mut expected));
    assert!(restored.shared.read_histogram(&mut actual));
    assert_eq!(actual, expected);
    assert_eq!(save(&restored), save(&original));
}

#[test]
fn restoring_rejects_a_negative_or_unbounded_peak() {
    let mut analyzer = heard(RATE, 4_801);
    let bytes = save(&analyzer);
    for peak in [-1.0, f32::INFINITY, f32::NAN] {
        assert_rejected(&mut analyzer, &bytes, |state| state.peak = peak);
    }
}

#[test]
fn restoring_rejects_peak_histories_past_the_interpolator_reach() {
    let mut analyzer = heard(RATE, 4_801);
    let bytes = save(&analyzer);
    // Twice oversampling at 96 kHz reaches 25 samples back, four times at
    // 48 kHz only 13: 20 frames leave a cursor the 48 kHz tap cannot hold.
    let other = heard(96_000, 20);
    let histories = snapshot::read::<State>(other.name(), &save(&other)).unwrap().histories;
    assert_rejected(&mut analyzer, &bytes, |state| state.histories = histories);
}
