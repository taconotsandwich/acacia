use super::*;
use crate::mixer::{limits::RenderLimits, state::MixerEngine};
use crate::{AudioCommand, AudioConfig, VoiceId, VoiceSource, VoiceStart};

fn configured_stream(
    set: &mut StreamSet,
    count: &Arc<AtomicUsize>,
    decode_frames: usize,
    rate: u32,
) -> StreamingVoiceConsumer {
    let (producer, consumer) = streaming_voice_with_latency(rate, 1, 1000).unwrap();
    set.open(StreamRequest {
        restart: None,
        decode_frames,
        source: source(48_000, rate),
        codec: AudioCodec::Wav,
        source_rate: rate,
        start_frame: 0,
        looping: false,
        loop_region: None,
        release: None,
        producer,
        permit: StreamPermit::acquire(count, 2).unwrap(),
    });
    consumer
}

#[test]
fn worker_round_honors_each_streams_decode_quantum_without_starving_its_neighbor() {
    let count = Arc::new(AtomicUsize::new(0));
    let mut set = StreamSet::new(2, AudioDiagnostics::default());
    let small = configured_stream(&mut set, &count, 128, 48_000);
    let large = configured_stream(&mut set, &count, 4096, 48_000);
    assert_eq!(set.pump_round(false), 128 + 4096);
    assert_eq!(small.monitor().buffered_frames(), 128);
    assert_eq!(large.monitor().buffered_frames(), 4096);
    assert_eq!(set.pump_round(false), 128 + 4096);
    assert_eq!(small.monitor().buffered_frames(), 256);
    assert_eq!(large.monitor().buffered_frames(), 8192);
}

#[test]
fn small_and_large_refills_match_buffered_duration_and_pcm() {
    for decode_frames in [128, 1024, 16_384] {
        for rate in [8_000, 44_100, 192_000] {
            let count = Arc::new(AtomicUsize::new(0));
            let mut set = StreamSet::new(1, AudioDiagnostics::default());
            let consumer = configured_stream(&mut set, &count, decode_frames, rate);
            let mut stream = MixerEngine::new_from_config(&AudioConfig::default());
            let mut buffer = MixerEngine::new_from_config(&AudioConfig::default());
            for engine in [&mut stream, &mut buffer] {
                engine.prepare_render(RenderLimits::new(333, 1), 48_000);
            }
            stream
                .apply_command(AudioCommand::PlayStream {
                    voice_id: VoiceId(1),
                    stream: consumer,
                    release: None,
                    start: VoiceStart::default(),
                })
                .unwrap();
            buffer
                .apply_command(AudioCommand::PlayVoice {
                    voice_id: VoiceId(1),
                    source: VoiceSource::Buffer,
                    clip_data: (0..48_000)
                        .map(|frame| frame as f32 / 48_000.0)
                        .collect::<Vec<_>>()
                        .into(),
                    clip_sample_rate: rate,
                    clip_channels: 1,
                    start: VoiceStart::default(),
                })
                .unwrap();
            let expected = (48_000_u64 * 48_000).div_ceil(u64::from(rate)) as usize;
            for callback in 0..expected.div_ceil(333) + 1 {
                while set.pump_round(false) > 0 {}
                let mut actual = [0.0; 333];
                let mut reference = [0.0; 333];
                let operations = measure_memory_operations(|| {
                    stream.render(&mut actual, 333, 1, 48_000);
                    buffer.render(&mut reference, 333, 1, 48_000);
                });
                assert_eq!(operations.allocations, 0);
                assert_eq!(operations.deallocations, 0);
                for (index, (&sample, &expected)) in actual.iter().zip(&reference).enumerate() {
                    assert!(
                        (sample - expected).abs() < 1e-6,
                        "refill {decode_frames}, rate {rate}, callback {callback}, frame {index}: {sample}/{expected}"
                    );
                }
                assert_eq!(stream.active_voices.len(), buffer.active_voices.len());
                stream.drain_reclaims();
                buffer.drain_reclaims();
            }
            assert!(stream.active_voices.is_empty());
            assert_eq!(stream.diagnostics().stream_underrun_frames, 0);
        }
    }
}
