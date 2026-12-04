use super::*;
use acacia_audio_core::MAX_AUDIO_CHANNELS;

fn history(frames: usize, channels: usize) -> RecordedSidechainHistory {
    RecordedSidechainHistory {
        levels: vec![0.5; frames * 2],
        pcm: vec![0.25; frames * 2 * channels],
        channels,
        delay_frames: frames,
        range: 0..frames as u64 * 2,
    }
}

#[test]
fn consistent_histories_validate() {
    history(4, 2).validate(4, 2).unwrap();
    history(1, 1).validate(1, 1).unwrap();
    history(1, MAX_AUDIO_CHANNELS).validate(1, MAX_AUDIO_CHANNELS).unwrap();
    let mut partial = history(4, 1);
    partial.range = 3..5;
    partial.validate(4, 1).unwrap();
    partial.range = 6..6;
    partial.validate(4, 1).unwrap();
    let mut silent = history(4, 1);
    silent.levels.fill(0.0);
    silent.pcm.fill(-1.0);
    silent.validate(4, 1).unwrap();
}

#[test]
fn inconsistent_histories_are_rejected() {
    let edit = |change: fn(&mut RecordedSidechainHistory)| {
        let mut history = history(4, 2);
        change(&mut history);
        history
    };
    let cases = [
        (history(0, 2), 0, 2),
        (history(4, 2), 3, 2),
        (history(4, 2), 4, 1),
        (history(4, 0), 4, 0),
        (history(1, MAX_AUDIO_CHANNELS + 1), 1, MAX_AUDIO_CHANNELS + 1),
        (edit(|history| history.delay_frames = 3), 4, 2),
        (edit(|history| history.channels = 1), 4, 2),
        (edit(|history| history.pcm.truncate(15)), 4, 2),
        (edit(|history| history.pcm[3] = f32::NAN), 4, 2),
        (edit(|history| history.levels.push(0.5)), 4, 2),
        (edit(|history| history.range.start = 9), 4, 2),
        (edit(|history| history.range = 0..9), 4, 2),
        (edit(|history| history.levels[0] = -0.125), 4, 2),
        (edit(|history| history.levels[7] = f32::INFINITY), 4, 2),
    ];
    for (history, frames, channels) in cases {
        assert!(
            matches!(
                history.validate(frames, channels),
                Err(AudioError::InvalidParameter { .. })
            ),
            "{history:?} for {frames} frames of {channels} channels"
        );
    }
}
