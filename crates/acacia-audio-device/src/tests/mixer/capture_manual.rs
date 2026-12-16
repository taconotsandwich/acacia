use super::*;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;

#[test]
fn an_existing_capture_follows_manual_mode_and_retains_pause_semantics() {
    let file = Scratch::new("manual-transition");
    let clock = Arc::new(acacia_audio_clock::DspClock::new(RATE));
    let (mut tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &file.0,
        &acacia_audio_core::AudioSpeakerLayout::stereo(),
        clock.clone(),
        &AudioCaptureOptions {
            buffer_ms: 1,
            ..float_options()
        },
        None,
    )
    .unwrap();
    let block = clip(BLOCK);
    tap.analyze(&block, 2, RATE, 0);
    let dropped = handle.status().dropped_frames;
    assert!(dropped >= (BLOCK - 48) as u64);
    clock.set_manual_output(true);
    for frame in 1..4 {
        tap.analyze(&block, 2, RATE, frame * BLOCK as u64);
    }
    handle.set_paused(true).unwrap();
    tap.analyze(&block, 2, RATE, 4 * BLOCK as u64);
    handle.set_paused(false).unwrap();
    tap.analyze(&block, 2, RATE, 5 * BLOCK as u64);
    let status = handle.finish();
    assert_eq!(status.frames + status.dropped_frames, 5 * BLOCK as u64);
    assert_eq!(status.dropped_frames, dropped);
    assert!(status.finished && status.error.is_none(), "{status:?}");
    let actual = read_back(&file.0).1;
    let prefix = (BLOCK as u64 - dropped) as usize * 2;
    assert_eq!(&actual[..prefix], &block[..prefix]);
    for chunk in actual[prefix..].chunks_exact(block.len()) {
        assert_eq!(chunk, &*block);
    }
}
