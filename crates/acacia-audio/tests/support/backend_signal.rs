use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    AudioBackend, AudioClip, AudioClock, AudioConfig, AudioInput, AudioInputOptions,
    AudioInputSession, AudioPlugin, AudioState, ChannelMixMatrix, PlayOptions, VoiceMonitor,
};
use serde_json::json;

use super::backend_control::control;

pub(crate) fn duplex(
    backend: AudioBackend,
    output_device: &str,
    input_device: &str,
) -> (App, AudioInputSession, VoiceMonitor) {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        output_backend: Some(backend),
        output_device: Some(output_device.into()),
        buffer_size: 256,
        physical_voices: 2,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin);
    let format = app
        .world
        .resource::<AudioState>()
        .output_format()
        .unwrap()
        .clone();
    assert_eq!(format.backend, backend);
    assert_eq!(format.sample_rate, 48000);
    let clip = AudioClip::buffered([0.125, -0.25].repeat(48000).into(), 48000, 2, 48000, 1.0);
    let voice = app
        .world
        .resource_mut::<AudioState>()
        .play(
            &clip,
            &PlayOptions {
                looping: true,
                mix_matrix: Some(ChannelMixMatrix::new(2, 2, vec![1.0, 0.0, 0.0, 1.0]).unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = app
        .world
        .resource::<AudioState>()
        .voice_monitor(voice)
        .unwrap();
    let clock = AudioClock(app.world.resource::<AudioClock>().0.clone());
    let memory = app.world.resource::<acacia_audio::AudioState>().memory();
    let capture = app
        .world
        .resource_mut::<AudioInput>()
        .open(
            &AudioInputOptions {
                device: Some(input_device.into()),
                channels: 2,
                sample_rate: Some(48000),
                buffer_size: 256,
                ..Default::default()
            },
            &clock,
            &memory,
        )
        .unwrap();
    control(json!({"action": "connect"}));
    (app, capture, monitor)
}

pub(crate) fn read_signal(app: &mut App, capture: &mut AudioInputSession) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let after = capture.position().captured;
    let mut pcm = [0.0; 2048];
    let mut matching = 0;
    let mut last_frame = [0.0; 2];
    let mut peak = 0.0_f32;
    let mut read_frames = 0;
    let mut read_blocks = 0;
    let mut last_read = acacia_audio::AudioPcmRead::default();
    while matching < 512 {
        app.update();
        // Reads preserve host block boundaries. Drain the current queue so a server
        // delivering small packets cannot outpace one read per polling interval.
        let pending = capture.available_frames();
        let mut drained = 0;
        while drained < pending && matching < 512 {
            let consumed = capture.position().consumed;
            let read = capture.read(&mut pcm).unwrap();
            last_read = read;
            if read.frames == 0 {
                break;
            }
            read_frames += read.frames;
            read_blocks += 1;
            drained += read.frames;
            for (offset, frame) in pcm[..read.frames * 2].as_chunks::<2>().0.iter().enumerate() {
                if consumed + (offset as u64) < after {
                    continue;
                }
                last_frame = *frame;
                peak = peak.max(frame[0].abs()).max(frame[1].abs());
                if (frame[0] - 0.125).abs() < 0.001 && (frame[1] + 0.25).abs() < 0.001 {
                    matching += 1;
                } else {
                    matching = 0;
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "stereo loopback did not arrive: last={last_frame:?}, peak={peak}, read_frames={read_frames}, read_blocks={read_blocks}, last_read={last_read:?}, available={}, diagnostics={:?}, position={:?}, clock={}, error={:?}",
            capture.available_frames(),
            capture.diagnostics(),
            capture.position(),
            app.world.resource::<AudioClock>().0.current_samples(),
            capture.error(),
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
