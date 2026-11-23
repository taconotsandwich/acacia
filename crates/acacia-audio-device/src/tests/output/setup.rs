use super::*;
use crate::output::runtime::OutputPlatform;
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::clock::DspClock;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn playing_output(
    platform: OutputPlatform,
    requested_frames: u32,
    sample_rate: u32,
    callback_frames: usize,
) -> crate::output::runtime::PreparedRuntime {
    let config = AudioConfig {
        // An inherited mixer clock determines the transport rate on replacement.
        sample_rate: 22_050,
        buffer_size: requested_frames,
        physical_voices: 2,
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    };
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let runtime = crate::output::runtime::prepare(
        platform,
        &config,
        callback_frames,
        1,
        AudioDiagnostics::default(),
        control,
        Some(Arc::new(DspClock::new(sample_rate))),
    )
    .expect("output setup should accept the inherited mixer configuration");
    assert_eq!(runtime.access.clock.sample_rate(), sample_rate);
    runtime.access.publish(AudioOutputMode::Realtime);
    runtime
        .commands
        .try_send(RuntimeAudioCommand {
            generation,
            command: acacia_audio_mixer::command::AudioCommand::PlayVoice {
                voice_id: acacia_audio_core::VoiceId(1),
                source: acacia_audio_mixer::voice::source::VoiceSource::Buffer,
                clip_data: vec![0.25; sample_rate as usize + callback_frames].into(),
                clip_sample_rate: sample_rate,
                clip_channels: 1,
                start: acacia_audio_mixer::command::VoiceStart::default(),
            },
        })
        .unwrap();
    runtime.access.pump();
    runtime
}

#[test]
fn web_output_survives_ten_millisecond_device_bursts() {
    for rate in [44_100, 48_000, 96_000] {
        for requested_frames in [128, 256, 512, 1024] {
            for quantum in [128, 256] {
                let runtime = playing_output(
                    OutputPlatform::Web {
                        device_rate: Some(rate),
                    },
                    requested_frames,
                    rate,
                    quantum,
                );
                let mut output = vec![0.0; quantum];
                let mut browser_queued = 0;
                let device_frames = rate as usize / 100;
                for _ in 0..100 {
                    while browser_queued < device_frames {
                        let operations = measure_memory_operations(|| {
                            assert_eq!(
                                runtime
                                    .access
                                    .consumer
                                    .consumer
                                    .lock()
                                    .unwrap()
                                    .consumer
                                    .render(&mut output),
                                0,
                                "{rate} Hz, requested {requested_frames}, quantum {quantum}"
                            );
                        });
                        assert_eq!(
                            operations,
                            MemoryOperations {
                                allocations: 0,
                                deallocations: 0,
                                allocated_bytes: 0,
                                deallocated_bytes: 0,
                                peak_live_bytes: 0,
                            }
                        );
                        assert!(output.iter().all(|&sample| sample == 0.25));
                        browser_queued += quantum;
                    }
                    browser_queued -= device_frames;
                    runtime.access.pump();
                }
            }
        }
    }
}

#[test]
fn output_setup_preserves_native_and_larger_requested_buffers() {
    for (platform, requested, prepared_frames) in [
        (OutputPlatform::Native, 128, 256),
        (
            OutputPlatform::Web {
                device_rate: Some(48_000),
            },
            128,
            1024,
        ),
        (OutputPlatform::Web { device_rate: None }, 128, 2048),
        (OutputPlatform::Native, 2048, 4096),
        (
            OutputPlatform::Web {
                device_rate: Some(48_000),
            },
            2048,
            4096,
        ),
    ] {
        let runtime = playing_output(platform, requested, 48_000, 128);
        let mut output = [0.0; 128];
        for _ in 0..prepared_frames / output.len() {
            assert_eq!(
                runtime
                    .access
                    .consumer
                    .consumer
                    .lock()
                    .unwrap()
                    .consumer
                    .render(&mut output),
                0
            );
            assert_eq!(output, [0.25; 128]);
        }
        assert_eq!(
            runtime
                .access
                .consumer
                .consumer
                .lock()
                .unwrap()
                .consumer
                .render(&mut output),
            output.len()
        );
        assert_eq!(output, [0.0; 128]);
    }
}

#[test]
fn web_bursts_survive_device_resampling_with_an_inherited_mixer_clock() {
    for mix_rate in [22_050, 48_000] {
        for device_rate in [44_100, 48_000, 96_000] {
            for quantum in [128, 256] {
                let source_frames = acacia_audio_core::resample::streaming_input_frames(
                    quantum,
                    1.0,
                    f64::from(mix_rate),
                    device_rate,
                );
                let runtime = playing_output(
                    OutputPlatform::Web {
                        device_rate: Some(device_rate),
                    },
                    128,
                    mix_rate,
                    source_frames,
                );
                let consumer = &runtime.access.consumer;
                consumer.activate(
                    601,
                    crate::session::Session::for_clock(&runtime.access.clock).device_epoch(),
                );
                let mut adapter = convert::FormatAdapter::new(
                    consumer.format,
                    acacia_audio_mixer::pcm::AudioPcmFormat {
                        sample_rate: device_rate,
                        channels: 1,
                    },
                    &consumer.mix_layout,
                    &consumer.memory,
                )
                .unwrap();
                let mut output = vec![0.0; quantum];
                let mut queued = 0;
                let device_frames = device_rate as usize / 100;
                for burst in 0..100 {
                    while queued < device_frames {
                        let operations = measure_memory_operations(|| {
                            assert_eq!(
                                consumer.render(601, &mut adapter, &mut output),
                                0,
                                "mix {mix_rate}, device {device_rate}, quantum {quantum}, burst {burst}, queued {queued}"
                            );
                        });
                        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
                        assert!(output.iter().all(|&sample| (sample - 0.25).abs() < 1e-5));
                        queued += quantum;
                    }
                    queued -= device_frames;
                    runtime.access.pump();
                }
                assert_eq!(runtime.access.clock.sample_rate(), mix_rate);
            }
        }
    }
}
