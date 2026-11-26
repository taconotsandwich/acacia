use super::*;
use crate::mixer::state::MixerEngine;
use crate::{AudioCommand, AudioConfig, VoiceStart};
use acacia_audio_core::RenderLimits;
use acacia_audio_core::VoiceId;
use acacia_audio_voice::voice::source::VoiceSource;

fn paired_voice(
    set: &mut StreamSet,
    count: &Arc<StreamCounter>,
    rate: u32,
    region: std::ops::Range<u64>,
    start: u64,
) -> AudioCommand {
    let (producer, stream) = streaming_voice_with_latency(rate, 1, 100).unwrap();
    let (release, consumer) = if region.end < 32 {
        let (producer, consumer) = streaming_voice_with_latency(rate, 1, 100).unwrap();
        (Some(producer), Some(consumer))
    } else {
        (None, None)
    };
    set.open(
        StreamRequest {
            restart: None,
            buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
                decode_frames: 1024,
                // The synchronous fixture refills before one 64-frame callback; its
                // 100-frame ring must target enough PCM to cover the whole callback.
                refill_percent: 100,
                ..Default::default()
            },
            source: source(32, rate),
            codec: AudioCodec::Wav,
            source_rate: rate,
            start_frame: start,
            looping: true,
            loop_region: Some(region.clone()),
            release,
            producer,
            permit: StreamPermit::acquire(count, 1).unwrap(),
        }
        .prepare()
        .unwrap(),
    );
    AudioCommand::PlayStream {
        voice_id: VoiceId(1),
        stream,
        release: consumer,
        start: VoiceStart {
            start_frame: start,
            looping: true,
            loop_region: Some(region),
            ..Default::default()
        },
    }
}

#[test]
fn prefetched_loops_key_off_into_the_outro_without_allocating_or_using_an_extra_voice_slot() {
    let mut set = StreamSet::new(
        1,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    engine
        .prepare_render(RenderLimits::new(64, 1), 1_000)
        .unwrap();
    engine
        .apply_command(paired_voice(&mut set, &count, 1_000, 8..16, 0))
        .unwrap();
    for _ in 0..8 {
        set.pump(1_024, false);
    }
    assert_eq!(count.load(Ordering::Acquire), 1);
    assert!(StreamPermit::acquire(&count, 1).is_err());
    let mut before = [0.0; 35];
    let mut after = [0.0; 30];
    let operations = measure_memory_operations(|| {
        engine.render(&mut before, 35, 1, 1_000);
        engine
            .apply_command(AudioCommand::KeyOffVoice {
                voice_id: VoiceId(1),
            })
            .unwrap();
        engine.render(&mut after, 30, 1, 1_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    for (frame, sample) in before.iter().enumerate() {
        let source = if frame < 16 {
            frame
        } else {
            8 + (frame - 8) % 8
        };
        assert_eq!(*sample, source as f32 / 32.0);
    }
    for (frame, sample) in after.iter().enumerate() {
        assert_eq!(
            *sample,
            if frame < 21 {
                (11 + frame) as f32 / 32.0
            } else {
                0.0
            }
        );
    }
    assert!(engine.active_voices.is_empty());
    engine.drain_reclaims();
    set.pump(0, false);
    assert!(set.is_empty());
    assert_eq!(count.load(Ordering::Acquire), 0);
}

#[test]
fn loop_and_release_resampling_match_buffered_playback_at_fractional_pitch_and_rate() {
    for (source_rate, output_rate, playback_rate) in [
        (44_100, 48_000, 0.7),
        (48_000, 44_100, 1.3),
        (8_000, 48_000, 1.1),
    ] {
        for region in [8..16, 0..32] {
            for start in [0, 9] {
                let mut set = StreamSet::new(
                    1,
                    AudioDiagnostics::default(),
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
                let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
                let mut stream = MixerEngine::new_from_config(&AudioConfig::default());
                let mut buffer = MixerEngine::new_from_config(&AudioConfig::default());
                stream
                    .prepare_render(RenderLimits::new(7, 1), output_rate)
                    .unwrap();
                buffer
                    .prepare_render(RenderLimits::new(7, 1), output_rate)
                    .unwrap();
                let mut command =
                    paired_voice(&mut set, &count, source_rate, region.clone(), start);
                let AudioCommand::PlayStream { start: options, .. } = &mut command else {
                    unreachable!()
                };
                options.playback_rate = playback_rate;
                buffer
                    .apply_command(AudioCommand::PlayVoice {
                        voice_id: VoiceId(1),
                        source: VoiceSource::Buffer,
                        clip_data: (0..32).map(|i| i as f32 / 32.0).collect::<Vec<_>>().into(),
                        clip_sample_rate: source_rate,
                        clip_channels: 1,
                        start: VoiceStart {
                            playback_rate,
                            start_frame: start,
                            looping: true,
                            loop_region: Some(region.clone()),
                            ..Default::default()
                        },
                    })
                    .unwrap();
                stream.apply_command(command).unwrap();
                for _ in 0..8 {
                    set.pump(1_024, false);
                }
                for callback in 0..50 {
                    if callback == 11 {
                        for engine in [&mut stream, &mut buffer] {
                            engine
                                .apply_command(AudioCommand::KeyOffVoice {
                                    voice_id: VoiceId(1),
                                })
                                .unwrap();
                        }
                    }
                    let mut actual = [0.0; 7];
                    let mut expected = [0.0; 7];
                    let operations = measure_memory_operations(|| {
                        stream.render(&mut actual, 7, 1, output_rate);
                        buffer.render(&mut expected, 7, 1, output_rate);
                    });
                    assert_eq!(operations.allocations, 0);
                    assert_eq!(operations.deallocations, 0);
                    assert_eq!(
                        actual, expected,
                        "rate={source_rate}/{output_rate} playback_rate={playback_rate} region={region:?} start={start} callback={callback}"
                    );
                    set.pump(1_024, false);
                    stream.drain_reclaims();
                    buffer.drain_reclaims();
                }
                assert!(stream.active_voices.is_empty());
                assert!(buffer.active_voices.is_empty());
                set.pump(0, false);
                assert_eq!(count.load(Ordering::Acquire), 0);
            }
        }
    }
}

#[test]
fn rejected_outro_command_reclaims_both_consumers_off_the_callback() {
    let mut set = StreamSet::new(
        1,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let mut command = paired_voice(&mut set, &count, 48_000, 8..16, 0);
    let AudioCommand::PlayStream {
        release: Some(_),
        start,
        ..
    } = &mut command
    else {
        unreachable!()
    };
    // An outro stream without a loop region to leave is rejected.
    start.loop_region = None;
    let operations = measure_memory_operations(|| {
        engine.apply_command(command).unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(engine.diagnostics().voices_rejected, 1);
    assert!(engine.active_voices.is_empty());
    engine.drain_reclaims();
    set.pump(0, false);
    assert_eq!(count.load(Ordering::Acquire), 0);
}

#[test]
fn a_loop_end_more_than_two_to_the_thirty_second_frames_ahead_decodes_to_the_clip_end_and_loops() {
    let mut set = StreamSet::new(
        1,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    engine
        .prepare_render(RenderLimits::new(64, 1), 1_000)
        .unwrap();
    // The loop end lies 2^32 + 8 frames past the decoder, so a span cut to
    // 32 bits would stop the 32-frame clip after 8 frames.
    engine
        .apply_command(paired_voice(&mut set, &count, 1_000, 8..(1 << 32) + 8, 0))
        .unwrap();
    for _ in 0..8 {
        set.pump(1_024, false);
    }
    let mut output = [0.0; 64];
    engine.render(&mut output, 64, 1, 1_000);
    for (frame, sample) in output.iter().enumerate() {
        // The clip runs out before the loop end and restarts at the loop start.
        let source = if frame < 32 {
            frame
        } else {
            8 + (frame - 8) % 24
        };
        assert_eq!(*sample, source as f32 / 32.0, "frame {frame}");
    }
}
