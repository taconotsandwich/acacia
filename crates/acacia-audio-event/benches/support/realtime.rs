use acacia_audio_clock::Fade;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::{BusId, ChannelMixMatrix, SpeakerLayout, VoiceId};
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::command::{AudioCommand, VoiceStart};
use acacia_audio_mixer::config::{AudioConfig, BusConfig, MasterConfig};
use acacia_audio_mixer::mixer::{
    reclaim::reclaim_channel,
    state::{MixerEngine, MixerEngineInternal},
};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::stream::worker::StreamDriver;
use acacia_audio_voice::stream::worker::StreamOpen;
use acacia_audio_voice::voice::source::VoiceSource;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const FRAMES: usize = 512;
const PHYSICAL: usize = 64;
const PLAYS: usize = 200;
const CALLBACKS: usize = 128;
pub const CALLBACK_DEADLINE_NS: f64 = FRAMES as f64 * 1_000_000_000.0 / RATE as f64;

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

fn wav_bytes(rate: u32) -> Vec<u8> {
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
    bytes.into_inner()
}

#[cfg_attr(test, allow(dead_code))]
pub fn prepare(destination: &std::path::Path) {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "the realtime WAV must be generated before benchmark execution"
    );
    std::fs::create_dir_all(destination).expect("create realtime audio fixture directory");
    std::fs::write(destination.join("audio-44100.wav"), wav_bytes(44_100))
        .expect("stage the realtime audio fixture");
}

fn wav(timed: bool) -> StreamSource {
    let bytes = if timed {
        let destination = std::env::var_os("ACACIA_BENCH_FIXTURE")
            .expect("the realtime audio fixture must be prepared");
        std::fs::read(std::path::Path::new(&destination).join("audio-44100.wav"))
            .expect("read the prepared realtime audio fixture")
    } else {
        wav_bytes(44_100)
    };
    StreamSource::Bytes(bytes.into())
}

#[cfg_attr(test, allow(dead_code))]
pub fn run(timed: bool) {
    #[cfg(all(target_os = "macos", feature = "test-support"))]
    if timed {
        acacia_audio_device::testing::configure_render_thread()
            .expect("the benchmark must use the production render-thread QoS");
    }
    for matrix in [false, true] {
        run_with_matrix(timed, matrix, |render| render());
    }
}

pub fn run_with_matrix(timed: bool, matrix: bool, mut check_memory: impl FnMut(&mut dyn FnMut())) {
    let default_mix_matrix = matrix
        .then(|| ChannelMixMatrix::for_layouts(&SpeakerLayout::stereo(), &SpeakerLayout::stereo()));
    let cases = if matrix {
        [
            "audio.realtime.matrix.96000",
            "audio.realtime.matrix.191254",
        ]
    } else {
        ["audio.realtime.96000", "audio.realtime.191254"]
    };
    for ((buffer_rate, buffer_pitch, stream_pitch), case) in
        [(96_000, 0.73, 1.137), (191_254, 4.0, 3.975)]
            .into_iter()
            .zip(cases)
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
            Arc::new(acacia_audio_clock::DspClock::new(RATE)),
            acacia_audio_core::RenderLimits::new(FRAMES, 2),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let pcm = signal(buffer_rate);
        let encoded = wav(timed);
        let mut commands = Vec::with_capacity(PLAYS);
        let mut monitors = Vec::with_capacity(PLAYS / 2);
        for id in 0..PLAYS {
            let start = VoiceStart {
                default_mix_matrix: default_mix_matrix.as_ref().map(|matrix| {
                    acacia_audio_core::PreparedMixMatrix::copy(
                        matrix,
                        &acacia_audio_core::AudioMemory::default(),
                    )
                    .unwrap()
                }),
                monitor: Some(acacia_audio_voice::voice::monitor::VoiceMonitor::default()),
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
                        buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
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
                monitors.push(stream.monitor());
                AudioCommand::PlayStream {
                    voice_id: VoiceId(id as u32),
                    stream,
                    release,
                    start,
                }
            });
        }
        wait_for_buffers(&monitors, 24_000);
        let mut commands = commands.into_iter();
        let mut output = [0.0_f32; FRAMES * 2];
        let mut previous = [0.0_f32; 2];
        let mut maximum_delta = 0.0_f32;
        let mut energy = 0.0_f64;
        let mut maximum_callback = Duration::ZERO;
        let mut maximum_apply = Duration::ZERO;
        let mut deadline_misses = 0;
        let deadline = Duration::from_secs_f64(CALLBACK_DEADLINE_NS / 1_000_000_000.0);
        for callback in 0..CALLBACKS {
            if !timed {
                wait_for_buffers(&monitors, 4096);
            }
            let frame_start = timed.then(Instant::now);
            let count = if callback == 0 { PHYSICAL } else { 17 };
            check_memory(&mut || {
                for command in commands.by_ref().take(count) {
                    mixer.apply_command(command).unwrap();
                }
                if let Some(start) = frame_start {
                    maximum_apply = maximum_apply.max(start.elapsed());
                }
                mixer.render(&mut output, FRAMES, 2, RATE);
            });
            if let Some(start) = frame_start {
                let elapsed = start.elapsed();
                maximum_callback = maximum_callback.max(elapsed);
                deadline_misses += u64::from(elapsed > deadline);
            }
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
            if let Some(start) = frame_start {
                std::thread::sleep(deadline.saturating_sub(start.elapsed()));
            }
        }
        assert!(commands.next().is_none());
        let stats = diagnostics.snapshot();
        let rms = (energy / (CALLBACKS * FRAMES * 2) as f64).sqrt();
        assert_eq!(stats.voices_rejected, 0);
        assert!(rms > 0.01, "acceptance must render audible signal");
        assert!(
            maximum_delta < 0.06,
            "sample discontinuity: {maximum_delta}"
        );
        if timed {
            record(
                case,
                "callback",
                "nanoseconds",
                maximum_callback.as_secs_f64() * 1_000_000_000.0,
            );
            record(
                case,
                "apply",
                "nanoseconds",
                maximum_apply.as_secs_f64() * 1_000_000_000.0,
            );
            record(case, "deadline-misses", "count", deadline_misses as f64);
            record(
                case,
                "underrun-frames",
                "count",
                stats.stream_underrun_frames as f64,
            );
            record(
                case,
                "starvations",
                "count",
                stats.stream_starvations as f64,
            );
            acacia_benchmark_support::record_context(
                "audio.callback-deadline-ns",
                &CALLBACK_DEADLINE_NS.to_string(),
            );
        } else {
            assert_eq!(stats.stream_starvations, 0);
        }
        drop(mixer);
        drop(driver);
    }
}

fn wait_for_buffers(
    monitors: &[acacia_audio_voice::voice::stream::StreamingVoiceMonitor],
    frames: usize,
) {
    for _ in 0..10_000_000 {
        if monitors
            .iter()
            .all(|monitor| monitor.buffered_frames() >= frames)
        {
            return;
        }
        std::thread::yield_now();
    }
    panic!("decoder worker failed to make progress while preparing callback input");
}

fn record(case: &str, stage: &str, metric: &str, value: f64) {
    acacia_benchmark_support::set_case(&format!("{case}.{stage}"));
    acacia_benchmark_support::record_measurement(metric, value);
}
