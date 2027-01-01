use crate::{AudioState, source_graph::AudioSourceGraphDefinition, source_graph::SourceGraphNodeKind};
use acacia_audio_clock::AudioFade;
use acacia_audio_codec::stream::buffers::AudioStreamBufferOptions;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioError, clip::AudioClip, clip::AudioClipData};
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use acacia_audio_source_graph::{AudioGraphPin, AudioGraphReplacementState, AudioSourceGraphOptions};
use acacia_audio_voice::stream::restart::GraphStream;
use acacia_audio_voice::stream::restart::GraphStreamContext;
use acacia_audio_voice::stream::restart::RestartSignal;

#[path = "manual.rs"]
mod manual;
use acacia_audio_core::AudioCodec;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::mixer::state::render::graph_clip::MixerGraphClip;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

#[test]
fn graph_reader_capacity_is_reserved_before_decoding_its_prefix() {
    let (_, reclaims) = reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaims,
        Arc::new(acacia_audio_clock::DspClock::new(1000)),
        acacia_audio_core::RenderLimits::new(128, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let memory = acacia_audio_core::AudioMemory::default();
    let context = GraphStreamContext {
        driver: &driver,
        memory: &memory,
        buffers: AudioStreamBufferOptions {
            ring_ms: 100,
            ..Default::default()
        },
    };
    let (mut clip, _) = clip(32, 1000);
    let file = tempfile::NamedTempFile::new().unwrap();
    let AudioClipData::Streaming { path, encoded, .. } = acacia_audio_core::engine::clip_data_mut(&mut clip) else {
        unreachable!()
    };
    std::fs::write(file.path(), encoded.take().unwrap()).unwrap();
    *path = file.path().into();
    let prepared = PreparedDecoder::new(
        AudioCodec::Wav,
        StreamSource::Path(path.clone()),
        Some((clip.sample_rate, clip.channels)),
        Some(&memory),
    )
    .unwrap();
    let reader = memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
        .reserved_bytes;
    drop(prepared);
    let path_storage = memory.usage(None).reserved_bytes;
    assert!(path_storage > 0);
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Streams), reader - 1)
        .unwrap();
    assert!(matches!(
        context.open(&clip, false),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, path_storage);
    assert_eq!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Samples))
            .peak_bytes,
        0
    );
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Streams), reader)
        .unwrap();
    let prefix = context.open(&clip, false).unwrap();
    assert!(matches!(prefix, GraphStream::Buffered(_)));
    assert_eq!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
            .reserved_bytes,
        0
    );
    drop(prefix);
    assert_eq!(memory.usage(None).reserved_bytes, path_storage);
    drop(clip);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    driver.shutdown();
}

fn clip(frames: usize, rate: u32) -> (AudioClip, Vec<f32>) {
    let samples: Vec<_> = (0..frames).map(|i| 0.2 + (i as f32 * 0.013).sin() * 0.1).collect();
    let mut bytes = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
    for &sample in &samples {
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();
    (
        acacia_audio_core::engine::streaming_encoded_clip(
            "graph.wav".into(),
            AudioCodec::Wav,
            bytes.into_inner().into(),
            rate,
            1,
            frames as u64,
            frames as f64 / f64::from(rate),
        ),
        samples,
    )
}

#[test]
fn graph_stream_restarts_immediately_from_bounded_prefix_and_continues_after_eof() {
    let (_, reclaims) = reclaim_channel(4, &acacia_audio_core::AudioMemory::default()).unwrap();
    let diagnostics = AudioDiagnostics::default();
    let driver = StreamDriver::new(
        4,
        diagnostics.clone(),
        reclaims,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(512, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let context = GraphStreamContext {
        memory: &acacia_audio_core::AudioMemory::default(),
        driver: &driver,
        buffers: AudioStreamBufferOptions {
            ring_ms: 100,
            decode_frames: 128,
            ..Default::default()
        },
    };
    let (clip, expected) = clip(500, 1000);
    let mut source = MixerGraphClip::new(&clip, 1000, false, true, Some(context), context.memory).unwrap();
    // Retrigger before the worker can acknowledge every request. Each opening
    // must remain available even when several intermediate replies are stale.
    for _ in 0..12 {
        let mut actual = [0.0; 8];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            source.restart();
            for value in &mut actual {
                let mut frame = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
                let (finished, missing) = source.sample(0, 1.0, &mut frame);
                assert!(!finished);
                assert_eq!(missing, 0);
                *value = frame[0];
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(actual, expected[..8]);
    }
    for _ in 0..2 {
        source.restart();
        let mut actual = Vec::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            assert!(
                std::time::Instant::now() < deadline,
                "stream worker did not make progress"
            );
            let mut frame = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let (finished, missing) = source.sample(actual.len() as u64, 1.0, &mut frame);
            if missing != 0 {
                std::thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
            actual.push(frame[0]);
            if finished {
                break;
            }
        }
        assert_eq!(actual, expected);
    }
    drop(source);
    driver.shutdown();
}

#[test]
fn short_streams_use_only_the_bounded_cache_and_long_loops_keep_their_boundary() {
    let (_, reclaims) = reclaim_channel(4, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        4,
        AudioDiagnostics::default(),
        reclaims,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(512, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let context = GraphStreamContext {
        memory: &acacia_audio_core::AudioMemory::default(),
        driver: &driver,
        buffers: AudioStreamBufferOptions {
            ring_ms: 100,
            decode_frames: 128,
            ..Default::default()
        },
    };
    for frames in [0, 7, 100, 213] {
        let (clip, expected) = clip(frames, 1000);
        let mut source = MixerGraphClip::new(&clip, 1000, true, true, Some(context), context.memory).unwrap();
        let mut rendered = 0;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rendered < frames * 3 {
            assert!(std::time::Instant::now() < deadline);
            let mut value = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let (finished, missing) = source.sample(rendered as u64, 1.0, &mut value);
            if missing != 0 {
                std::thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
            assert!(!finished);
            assert_eq!(value[0], expected[rendered % frames]);
            rendered += 1;
        }
        if frames == 0 {
            let mut value = [f32::NAN; acacia_audio_core::MAX_AUDIO_CHANNELS];
            assert_eq!(source.sample(0, 1.0, &mut value), (true, 0));
            assert_eq!(value, [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
        }
    }
    driver.shutdown();
}

#[test]
fn graph_stream_nodes_share_the_global_stream_limit_and_drop_without_callback_destruction() {
    let (clip, expected) = clip(20_000, 48_000);
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "long".into(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    let graph = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            AudioSourceGraphOptions::default(),
            |_| Some(Arc::new(clip.clone())),
        )
        .unwrap();
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        max_stream_voices: 1,
        stream_ring_ms: 100,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let voice = audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    assert!(matches!(
        audio.play(&graph, &AudioPlayOptions::default()),
        Err(AudioError::NoVoiceSlot)
    ));
    let mut output = [0.0; 32];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        mixer.render(&mut output, 32, 1, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(output, expected[..32]);
    audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(rx.recv().unwrap()).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn stale_worker_replies_cannot_replace_a_new_prefix_or_clear_retained_samples() {
    use acacia_audio_voice::voice::stream::{StreamingReadStatus, streaming_voice_with_latency};
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 1, 100).unwrap();
    let mut source = consumer.claim();
    let signal = RestartSignal::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let first = signal.request();
    source.set_restart_prefix(Arc::from([0.1, 0.2, 0.3, 0.4]), Arc::clone(&signal), first);
    producer.write_interleaved(&[0.9; 30]);
    signal.publish(first, producer.generation());
    source.restart();
    let current = signal.requested();
    signal.publish(first, producer.generation());
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(source.synchronize_resample_generation(), Some(false));
        let read = source.pull_resample_input(8);
        assert_eq!(read.frames_read, 4);
        assert_eq!(read.status, StreamingReadStatus::Running);
        assert_eq!(source.resample_input(), [0.1, 0.2, 0.3, 0.4]);
        source.discard_resample_input(2);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let generation = producer.flush();
    producer.write_interleaved(&[0.5, 0.6]);
    producer.finish();
    signal.publish(current, generation);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(source.synchronize_resample_generation(), Some(false));
        let read = source.pull_resample_input(8);
        assert_eq!(read.frames_read, 2);
        assert_eq!(read.status, StreamingReadStatus::Ended);
        assert_eq!(source.resample_input(), [0.3, 0.4, 0.5, 0.6]);
        source.discard_resample_input(4);
        assert!(source.resample_input_drained());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn cached_prefix_handoff_preserves_resampler_history_at_fractional_rates() {
    let (_, reclaims) = reclaim_channel(4, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        4,
        AudioDiagnostics::default(),
        reclaims,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(512, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let context = GraphStreamContext {
        memory: &acacia_audio_core::AudioMemory::default(),
        driver: &driver,
        buffers: AudioStreamBufferOptions {
            ring_ms: 20,
            decode_frames: 128,
            ..Default::default()
        },
    };
    let (streamed, samples) = clip(2000, 44_100);
    let buffered = AudioClip::buffered(samples.into(), 44_100, 1, 2000, 2000.0 / 44_100.0);
    for playback_rate in [0.5, 1.0, 1.5, 4.0] {
        let mut streamed = MixerGraphClip::new(&streamed, 48_000, false, true, Some(context), context.memory).unwrap();
        let mut buffered = MixerGraphClip::new(
            &buffered,
            48_000,
            false,
            true,
            None,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut rendered = 0;
        loop {
            assert!(std::time::Instant::now() < deadline);
            let mut actual = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let (ended, missing) = streamed.sample(rendered, playback_rate, &mut actual);
            // The offline loop may outrun the worker. This fixture is strictly
            // positive, so silence identifies a missing output frame even when
            // a sub-unity rate has not accumulated one whole missing source frame.
            if missing != 0 || (actual.iter().all(|sample| *sample == 0.0) && !ended) {
                std::thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
            let mut expected = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let (expected_end, _) = buffered.sample(rendered, playback_rate, &mut expected);
            assert!(
                (actual[0] - expected[0]).abs() < 1e-6,
                "playback_rate {playback_rate}, frame {rendered}: {actual:?} vs {expected:?}"
            );
            assert_eq!(ended, expected_end);
            rendered += 1;
            if ended {
                break;
            }
        }
    }
    driver.shutdown();
}

#[test]
fn full_stream_pool_rejects_graph_replacement_without_stopping_the_original() {
    let (clip, expected) = clip(20_000, 48_000);
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "long".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    let graph = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            AudioSourceGraphOptions::default(),
            |_| Some(Arc::new(clip.clone())),
        )
        .unwrap();
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        max_stream_voices: 1,
        stream_ring_ms: 100,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let voice = audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    assert!(matches!(
        audio.replace_graph(voice, &graph, 0, AudioFade::IMMEDIATE),
        Err(AudioError::NoVoiceSlot)
    ));
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        AudioGraphReplacementState::Idle
    );
    mixer.apply_command(rx.recv().unwrap()).unwrap();
    let mut output = [0.0; 32];
    mixer.render(&mut output, 32, 1, 48_000);
    assert_eq!(output, expected[..32]);
}

#[test]
fn graph_prefix_headroom_and_residency_share_the_sample_budget() {
    let (_, reclaims) = reclaim_channel(4, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        4,
        AudioDiagnostics::default(),
        reclaims,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(512, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let memory = acacia_audio_core::AudioMemory::default();
    let context = GraphStreamContext {
        driver: &driver,
        memory: &memory,
        buffers: AudioStreamBufferOptions {
            ring_ms: 100,
            ..Default::default()
        },
    };
    let (short, expected) = clip(7, 1000);
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 799)
        .unwrap();
    assert!(matches!(
        context.open(&short, false),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 800)
        .unwrap();
    let GraphStream::Buffered(prefix) = context.open(&short, false).unwrap() else {
        panic!("short prefix")
    };
    assert_eq!(&*prefix, expected.as_slice());
    assert_eq!(memory.samples().pcm_bytes, 28);
    assert_eq!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Samples))
            .peak_bytes,
        800
    );
    assert!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
            .reserved_bytes
            > 0
    );
    let retained = prefix.clone();
    drop(prefix);
    assert_eq!(memory.samples().pcm_bytes, 28);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let (long, _) = clip(500, 1000);
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Streams), 0)
        .unwrap();
    assert!(matches!(
        context.open(&long, false),
        Err(AudioError::MemoryBudget {
            category: Some(acacia_audio_core::AudioMemoryCategory::Streams),
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Streams), u64::MAX)
        .unwrap();
    let stream = context.open(&long, false).unwrap();
    assert_eq!(memory.samples().pcm_bytes, 400);
    driver.shutdown();
    assert_eq!(memory.samples().pcm_bytes, 400);
    drop(stream);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

use acacia_audio_codec::stream::decoder::storage::PreparedDecoder;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_voice::stream::worker::StreamDriver;
use std::sync::Arc;
