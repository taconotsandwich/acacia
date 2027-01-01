use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioCodec};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use std::sync::Arc;

fn clips(rate: u32, frames: usize) -> [AudioClip; 2] {
    let pcm: Arc<[f32]> = (0..frames * 2)
        .map(|sample| ((sample / 2) as f32 * 0.013).sin() * 0.25)
        .collect();
    let mut encoded = Vec::new();
    let mut writer = hound::WavWriter::new(
        std::io::Cursor::new(&mut encoded),
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for sample in pcm.iter() {
        writer.write_sample(*sample).unwrap();
    }
    writer.finalize().unwrap();
    let duration = frames as f64 / f64::from(rate);
    [
        AudioClip::buffered(pcm, rate, 2, frames as u64, duration),
        acacia_audio_core::engine::streaming_encoded_clip(
            "manual.wav".into(),
            AudioCodec::Wav,
            encoded.into(),
            rate,
            2,
            frames as u64,
            duration,
        ),
    ]
}

fn app() -> App {
    app_with_ring(1)
}

fn app_with_ring(ring_ms: u32) -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 256,
        stream_ring_ms: ring_ms,
        stream_decode_frames: 128,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn render(app: &App, frames: usize) -> Vec<f32> {
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let output = state.render(frames).unwrap();
    let diagnostics = state.diagnostics();
    assert_eq!(diagnostics.stream_underrun_frames, 0, "{diagnostics:?}");
    assert_eq!(diagnostics.stream_starvations, 0, "{diagnostics:?}");
    output
}

fn same(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    let differences = actual
        .iter()
        .zip(expected)
        .filter(|(a, b)| (*a - *b).abs() > 1e-6)
        .count();
    let first = actual.iter().zip(expected).position(|(a, b)| (*a - *b).abs() > 1e-6);
    assert_eq!(
        differences, 0,
        "streamed and buffered output differ; first sample {first:?}"
    );
}

#[test]
fn manual_encoded_streams_match_buffered_pcm_with_a_ring_smaller_than_a_block() {
    for (rate, pitch) in [(48_000, 1.0), (8_000, 0.5), (44_100, 1.3), (192_000, 3.5)] {
        let mut expected: Option<Vec<f32>> = None;
        for clip in clips(rate, 8192) {
            let mut app = app();
            AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
                .play(
                    &clip,
                    &AudioPlayOptions {
                        playback_rate: pitch,
                        ..Default::default()
                    },
                )
                .unwrap();
            let output = render(&app, 100_000);
            assert!(output.iter().any(|sample| *sample != 0.0));
            if let Some(expected) = &expected {
                same(&output, expected);
            } else {
                expected = Some(output);
            }
        }
    }
}

#[test]
fn manual_stream_seek_loop_and_key_off_match_buffered_playback() {
    let mut expected: Option<Vec<Vec<f32>>> = None;
    for clip in clips(48_000, 8192) {
        let mut app = app();
        let id = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    loop_region: Some(1024..3072),
                    ..Default::default()
                },
            )
            .unwrap();
        let mut output = vec![render(&app, 9001)];
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .seek(id, 0.03)
            .unwrap();
        output.push(render(&app, 2345));
        AudioState::of(&app.world.resource::<Audio>()).key_off(id).unwrap();
        output.push(render(&app, 20_000));
        if let Some(expected) = &expected {
            for (output, expected) in output.iter().zip(expected) {
                same(output, expected);
            }
        } else {
            expected = Some(output);
        }
    }
}

#[test]
fn manual_stream_live_loop_edits_do_not_depend_on_ring_size() {
    // Stream loop edits reopen behind a seek ramp, unlike buffered loop edits.
    // Exercise those same controls with small and large decoder rings.
    let clip = clips(48_000, 8192)[1].clone();
    let mut expected: Option<Vec<f32>> = None;
    for ring_ms in [200, 1] {
        let mut app = app_with_ring(ring_ms);
        let id = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    loop_region: Some(1024..3072),
                    ..Default::default()
                },
            )
            .unwrap();
        let mut output = render(&app, 9001);
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .set_loop_region(id, Some(512..4096))
            .unwrap();
        output.extend(render(&app, 6789));
        AudioState::of(&app.world.resource::<Audio>()).key_off(id).unwrap();
        output.extend(render(&app, 20_000));
        if let Some(expected) = &expected {
            same(&output, expected);
        } else {
            expected = Some(output);
        }
    }
}

#[test]
fn manual_encoded_reads_replay_with_a_small_ring_and_larger_decoded_buffer() {
    let mut app = app();
    let capture = AudioState::of(&app.world.resource::<Audio>())
        .capture_commands(Default::default())
        .unwrap();
    let clip = clips(48_000, 4096)[1].clone();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
        .unwrap();
    let output = render(&app, 5000);
    capture.stop();
    let bytes = serde_json::to_vec(&capture.snapshot()).unwrap();
    let mut replay = acacia_audio_device::command_capture::AudioCommandReplay::new(
        serde_json::from_slice(&bytes).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut actual = Vec::new();
    while !replay.is_finished() {
        let mut block = vec![0.0; 74];
        let frames = replay.render(&mut block).unwrap();
        actual.extend_from_slice(&block[..frames * 2]);
    }
    assert_eq!(actual, output);
}

#[test]
fn manual_encoded_event_layers_start_together_without_a_worker_tick() {
    let clips = clips(48_000, 4096);
    let mut expected: Option<Vec<f32>> = None;
    for clip in &clips {
        let mut app = app();
        let (_, gate) = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .play_event_group(
                &[(clip, AudioPlayOptions::default()), (clip, AudioPlayOptions::default())],
                false,
                Default::default(),
            )
            .unwrap();
        let output = render(&app, 5000);
        assert_eq!(gate.sample(), Some(0));
        if let Some(expected) = &expected {
            same(&output, expected);
        } else {
            expected = Some(output);
        }
    }
}

#[test]
fn manual_encoded_short_clip_finishes_without_a_priming_delay() {
    let mut expected: Option<Vec<f32>> = None;
    for clip in clips(48_000, 7) {
        let mut app = app();
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .play(&clip, &AudioPlayOptions::default())
            .unwrap();
        let output = render(&app, 128);
        assert!(output[..14].iter().any(|sample| *sample != 0.0));
        assert!(output[14..].iter().all(|sample| *sample == 0.0));
        if let Some(expected) = &expected {
            same(&output, expected);
        } else {
            expected = Some(output);
        }
    }
}

#[test]
fn manual_render_rejects_bad_encoded_input_without_waiting_forever() {
    let mut app = app();
    let clip = acacia_audio_core::engine::streaming_encoded_clip(
        "broken.wav".into(),
        AudioCodec::Wav,
        Arc::from(&b"broken"[..]),
        48_000,
        2,
        100,
        0.01,
    );
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
        .unwrap();
    assert!(render(&app, 1024).iter().all(|sample| *sample == 0.0));
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .diagnostics()
            .voices_rejected,
        1
    );
}
