use super::*;
use crate::config::{BusConfig, MasterConfig};
use crate::dsp::DspEffectConfig;
use acacia_audio_dsp::stream::source::StreamSource;
use acacia_audio_mixer::mixer::diagnostics::AudioDiagnostics;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::stream::worker::{StreamDriver, StreamOpen};
use crate::test_allocation::measure_memory_operations;
use std::time::{Duration, Instant};

#[path = "realtime/timing.rs"]
mod timing;

const RATE: u32 = 48_000;
const FRAMES: usize = 512;
const PHYSICAL: usize = 64;
const PLAYS: usize = 200;

fn config() -> AudioConfig {
    AudioConfig {
        physical_voices: PHYSICAL as u32,
        virtual_voices: PLAYS as u32,
        buffer_size: FRAMES as u32,
        sample_rate: RATE,
        master: MasterConfig {
            volume_db: 0.0,
            effects: vec![
                DspEffectConfig::LowPass {
                    cutoff: 12_000.0,
                    q: 0.707,
                },
                DspEffectConfig::Compressor {
                    threshold_db: -12.0,
                    ratio: 2.0,
                    attack_ms: 10.0,
                    release_ms: 100.0,
                    makeup_db: 0.0,
                },
                DspEffectConfig::Tremolo {
                    rate_hz: 2.5,
                    depth: 0.2,
                },
                DspEffectConfig::Limiter {
                    ceiling_db: -1.0,
                    lookahead_ms: 1.0,
                    release_ms: 50.0,
                },
            ],
            ..Default::default()
        },
        buses: vec![BusConfig {
            name: "Acceptance".into(),
            id: Some(1),
            effects: vec![
                DspEffectConfig::HighPass {
                    cutoff: 20.0,
                    q: 0.707,
                },
                DspEffectConfig::Delay {
                    time_ms: 25.0,
                    feedback: 0.15,
                    mix: 0.1,
                },
                DspEffectConfig::Reverb {
                    room_size: 0.5,
                    damping: 0.5,
                    pre_delay_ms: 3.0,
                    mix: 0.1,
                    decay_seconds: 0.3,
                },
                DspEffectConfig::Gain { gain_db: -1.0 },
            ],
            ..BusConfig::default()
        }],
        ..AudioConfig::default()
    }
}

fn signal(rate: u32) -> Arc<[f32]> {
    (0..rate)
        .flat_map(|frame| {
            let value = (std::f64::consts::TAU * 100.0 * frame as f64 / rate as f64).sin() as f32;
            [value, value * 0.9]
        })
        .collect()
}

fn wav(rate: u32) -> StreamSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for &sample in signal(rate).iter() {
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();
    StreamSource::Bytes(bytes.into_inner().into())
}

#[test]
#[ignore = "real-time acceptance: run with --release on the build host without competing builds"]
fn two_hundred_mixed_plays_with_sixty_four_voices_and_eight_effects() {
    mixed_plays(None);
}

#[test]
#[ignore = "real-time acceptance: run with --release on the build host without competing builds"]
fn two_hundred_mixed_plays_with_sixty_four_voices_and_eight_effects_and_default_matrices() {
    mixed_plays(Some(acacia_audio_core::ChannelMixMatrix::for_layouts(
        &acacia_audio_core::SpeakerLayout::stereo(),
        &acacia_audio_core::SpeakerLayout::stereo(),
    )));
}

fn mixed_plays(default_mix_matrix: Option<acacia_audio_core::ChannelMixMatrix>) {
    #[cfg(target_os = "macos")]
    crate::output::configure_render_thread().expect("production render-worker QoS");
    let deadline = Duration::from_secs_f64(FRAMES as f64 / RATE as f64);
    for (buffer_rate, buffer_pitch, stream_pitch) in [(96_000, 0.73, 1.137), (191_254, 4.0, 3.975)]
    {
        let config = config();
        let diagnostics = AudioDiagnostics::default();
        let (reclaim_tx, reclaim_rx) =
            reclaim_channel(PLAYS, &acacia_audio_core::AudioMemory::default()).unwrap();
        let mut mixer = MixerEngine::new_realtime(
            &config,
            diagnostics.clone(),
            reclaim_tx,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let driver = StreamDriver::new(
            PLAYS / 2,
            diagnostics.clone(),
            reclaim_rx,
            Arc::new(crate::DspClock::new(48_000)),
            crate::RenderLimits::new(512, 2),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let pcm = signal(buffer_rate);
        let encoded = wav(44_100);
        let mut commands = Vec::with_capacity(PLAYS);
        for id in 0..PLAYS {
            let start = VoiceStart {
                default_mix_matrix: default_mix_matrix.as_ref().map(|matrix| {
                    acacia_audio_core::PreparedMixMatrix::copy(
                        matrix,
                        &acacia_audio_core::AudioMemory::default(),
                    )
                    .unwrap()
                }),
                monitor: Some(crate::VoiceMonitor::default()),
                bus: BusId(1),
                looping: true,
                volume: 0.01,
                playback_rate: if id % 2 == 0 {
                    buffer_pitch
                } else {
                    stream_pitch
                },
                fade_in: Fade::linear(0.01),
                ..VoiceStart::default()
            };
            commands.push(if id % 2 == 0 {
                AudioCommand::PlayVoice {
                    voice_id: VoiceId(id as u32),
                    source: VoiceSource::Buffer,
                    clip_data: Arc::clone(&pcm),
                    clip_sample_rate: buffer_rate,
                    clip_channels: 2,
                    start,
                }
            } else {
                let (stream, release) = driver
                    .open(StreamOpen {
                        memory: acacia_audio_core::AudioMemory::default(),
                        source: encoded.clone(),
                        codec: acacia_audio_core::AudioCodec::Wav,
                        source_rate: 44_100,
                        channels: 2,
                        buffers: crate::StreamBufferOptions {
                            ring_ms: 1_500,
                            decode_frames: 1024,
                            ..Default::default()
                        },
                        start_frame: 0,
                        looping: true,
                        loop_region: None,
                        total_frames: 44_100,
                    })
                    .unwrap();
                AudioCommand::PlayStream {
                    voice_id: VoiceId(id as u32),
                    stream,
                    release,
                    start,
                }
            });
        }
        let priming = Instant::now();
        while commands.iter().any(|command| {
            matches!(command,
            AudioCommand::PlayStream { stream, .. } if stream.monitor().buffered_frames() < 24_000)
        }) {
            assert!(
                priming.elapsed() < Duration::from_secs(20),
                "decoder worker failed to prime"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut commands = commands.into_iter();
        let mut output = [0.0_f32; FRAMES * 2];
        let mut previous = [0.0_f32; 2];
        let mut maximum_delta = 0.0_f32;
        let mut energy = 0.0_f64;
        let mut maximum = Duration::ZERO;
        let mut maximum_callback = 0;
        let mut maximum_apply = Duration::ZERO;
        let mut total = Duration::ZERO;
        let mut timings = Vec::with_capacity(128);
        for callback in 0..128 {
            let cpu_start = timing::thread_cpu();
            let frame_start = Instant::now();
            let mut apply = Duration::ZERO;
            let count = if callback == 0 { PHYSICAL } else { 17 };
            let operations = measure_memory_operations(|| {
                for command in commands.by_ref().take(count) {
                    mixer.apply_command(command).unwrap();
                }
                apply = frame_start.elapsed();
                maximum_apply = maximum_apply.max(apply);
                mixer.render(&mut output, FRAMES, 2, RATE);
            });
            let elapsed = frame_start.elapsed();
            let cpu = cpu_start
                .zip(timing::thread_cpu())
                .map(|(start, end)| end.saturating_sub(start));
            timings.push(timing::Callback {
                wall: elapsed,
                apply,
                cpu,
            });
            if elapsed > maximum {
                maximum = elapsed;
                maximum_callback = callback;
            }
            total += elapsed;
            assert_eq!(operations.allocations, 0, "callback {callback} allocated");
            assert_eq!(
                operations.deallocations, 0,
                "callback {callback} deallocated"
            );
            assert_eq!(
                mixer.active_voices.len(),
                (PHYSICAL + callback * 17).min(PLAYS)
            );
            assert_eq!(
                mixer
                    .active_voices
                    .iter()
                    .filter(|voice| voice.physical_slot.is_some())
                    .count(),
                PHYSICAL
            );
            for frame in output.as_chunks::<2>().0 {
                for channel in 0..2 {
                    assert!(frame[channel].is_finite());
                    maximum_delta = maximum_delta.max((frame[channel] - previous[channel]).abs());
                    previous[channel] = frame[channel];
                    energy += f64::from(frame[channel]).powi(2);
                }
            }
            std::thread::sleep(deadline.saturating_sub(frame_start.elapsed()));
        }
        assert!(commands.next().is_none());
        let stats = diagnostics.snapshot();
        let rms = (energy / (128 * FRAMES * 2) as f64).sqrt();
        timing::report(&timings, maximum_callback);
        println!(
            "REALTIME_STREAM avg_us={} max_us={} underrun_frames={}",
            stats.stream_avg_micros, stats.stream_max_micros, stats.stream_underrun_frames
        );
        println!(
            "REALTIME_STAGES max_callback={maximum_callback} max_apply_ms={:.3} mean_ms={:.3}",
            maximum_apply.as_secs_f64() * 1000.0,
            total.as_secs_f64() * 1000.0 / 128.0
        );
        println!(
            "REALTIME plays={PLAYS} voices={PHYSICAL} effects=8 buffer_rate={buffer_rate} buffer_pitch={buffer_pitch} stream_pitch={stream_pitch} max_ms={:.3} deadline_ms={:.3} max_delta={maximum_delta:.6} rms={rms:.6} rejected={} starvations={}",
            maximum.as_secs_f64() * 1000.0,
            deadline.as_secs_f64() * 1000.0,
            stats.voices_rejected,
            stats.stream_starvations
        );
        assert_eq!(stats.voices_rejected, 0);
        assert_eq!(stats.stream_starvations, 0);
        assert!(rms > 0.01, "acceptance must render audible signal");
        assert!(
            maximum_delta < 0.06,
            "sample discontinuity: {maximum_delta}"
        );
        assert!(
            maximum < deadline,
            "callback exceeded its deadline: {maximum:?}"
        );
        drop(mixer);
        drop(driver);
    }
}
