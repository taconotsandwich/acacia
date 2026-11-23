use super::*;
use crate::AudioPlugin;
use acacia_app::App;
use acacia_audio_core::AudioClip;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::clock::dsp_clock::DspClockInternal;
use acacia_audio_mixer::mixer::capture::AudioCaptureOptions;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_loader::AssetLoaderPlugin;

#[test]
fn manual_render_captures_every_sample_through_a_ring_smaller_than_one_block() {
    let file = Scratch::new("manual-ring");
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(config());
    app.add_plugin(AudioPlugin::without_output());
    app.world
        .resource_mut::<AudioMixer>()
        .start_capture(
            BusId(0),
            &file.0,
            &AudioCaptureOptions {
                buffer_ms: 1,
                ..float_options()
            },
        )
        .unwrap();
    let source = AudioClip::buffered(clip(RATE as usize), RATE, 2, u64::from(RATE), 1.0);
    app.world
        .resource_mut::<AudioState>()
        .play(&source, &PlayOptions::default())
        .unwrap();
    let mut expected = Vec::new();
    for frames in [1, 513, 17, 4096, 8191, 37] {
        expected.extend(app.world.resource::<AudioState>().render(frames).unwrap());
    }
    let status = app
        .world
        .resource_mut::<AudioMixer>()
        .stop_capture(BusId(0))
        .unwrap()
        .unwrap();
    assert_eq!(status.frames as usize * 2, expected.len());
    assert_eq!(status.dropped_frames, 0);
    assert!(status.finished && status.error.is_none(), "{status:?}");
    assert!(expected.iter().any(|sample| *sample != 0.0));
    assert_eq!(read_back(&file.0).1, expected);
}

#[test]
fn an_existing_capture_follows_manual_mode_and_retains_pause_semantics() {
    let file = Scratch::new("manual-transition");
    let clock = Arc::new(acacia_audio_mixer::clock::DspClock::new(RATE));
    let (mut tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &file.0,
        &acacia_audio_core::SpeakerLayout::stereo(),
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
