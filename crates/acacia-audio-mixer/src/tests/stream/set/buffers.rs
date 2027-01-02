use super::*;
use crate::mixer::state::MixerEngine;
use crate::{AudioCommand, AudioMixerSettings, VoiceStart};
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_voice::voice::source::VoiceSource;

pub(super) fn configured_stream(
    set: &mut StreamSet,
    count: &Arc<StreamCounter>,
    decode_frames: usize,
    rate: u32,
) -> StreamingVoiceConsumer {
    let (producer, consumer) = streaming_voice_with_latency(rate, 1, 1000).unwrap();
    set.open(
        StreamRequest {
            restart: None,
            buffers: acacia_audio_codec::stream::buffers::AudioStreamBufferOptions::default()
                .with_decode_frames(decode_frames as u32),
            source: source(48_000, rate),
            codec: AudioCodec::Wav,
            source_rate: rate,
            start_frame: 0,
            looping: false,
            loop_region: None,
            release: None,
            producer,
            permit: StreamPermit::acquire(count, 2).unwrap(),
        }
        .prepare()
        .unwrap(),
    );
    consumer
}

#[test]
fn worker_round_honors_each_streams_decode_quantum_without_starving_its_neighbor() {
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut set = StreamSet::new(
        2,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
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
fn refill_and_prebuffer_thresholds_round_up_and_manual_rendering_fills_the_ring() {
    for prebuffer_percent in [0, 17, 33] {
        let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
        let mut set = StreamSet::new(
            1,
            AudioDiagnostics::default(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let (producer, consumer) = streaming_voice_with_latency(1000, 1, 101).unwrap();
        let buffers = acacia_audio_codec::stream::buffers::AudioStreamBufferOptions::default()
            .with_ring_ms(101)
            .with_decode_frames(128)
            .with_read_chunk_bytes(acacia_audio_codec::stream::buffers::default_read_chunk_bytes())
            .with_refill_percent(33)
            .with_prebuffer_percent(prebuffer_percent);
        buffers.validate().unwrap();
        set.open(
            StreamRequest {
                restart: None,
                buffers,
                source: source(2048, 1000),
                codec: AudioCodec::Wav,
                source_rate: 1000,
                start_frame: 0,
                looping: false,
                loop_region: None,
                release: None,
                producer,
                permit: StreamPermit::acquire(&count, 1).unwrap(),
            }
            .prepare()
            .unwrap(),
        );
        let monitor = consumer.monitor();
        let mut stream = consumer.claim();
        let threshold = match prebuffer_percent {
            0 => 0,
            17 => 18,
            _ => 34,
        };
        for frames in 0..34 {
            assert_eq!(stream.is_primed(), frames >= threshold);
            assert_eq!(set.pump(1, false), 1);
        }
        assert!(stream.is_primed());
        assert_eq!(monitor.buffered_frames(), 34);
        assert_eq!(set.pump_round(false), 0);
        let mut first = [0.0; 13];
        assert_eq!(stream.read_interleaved(&mut first, 13).frames_read, 13);
        assert_eq!(first, std::array::from_fn(|frame| frame as f32 / 2048.0));
        assert_eq!(set.pump_round(false), 13);
        assert_eq!(monitor.buffered_frames(), 34);
        assert_eq!(set.pump_round(true), 67);
        assert_eq!(monitor.buffered_frames(), 101);
        let mut rest = [0.0; 101];
        assert_eq!(stream.read_interleaved(&mut rest, 101).frames_read, 101);
        assert_eq!(rest, std::array::from_fn(|frame| (frame + 13) as f32 / 2048.0));
    }
}

#[test]
fn reaching_eof_exactly_at_the_refill_target_publishes_completion_without_another_round() {
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut set = StreamSet::new(
        1,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (producer, consumer) = streaming_voice_with_latency(1000, 1, 101).unwrap();
    set.open(
        StreamRequest {
            restart: None,
            buffers: acacia_audio_codec::stream::buffers::AudioStreamBufferOptions::default()
                .with_ring_ms(101)
                .with_decode_frames(128)
                .with_read_chunk_bytes(acacia_audio_codec::stream::buffers::default_read_chunk_bytes())
                .with_refill_percent(33)
                .with_prebuffer_percent(33),
            source: source(34, 1000),
            codec: AudioCodec::Wav,
            source_rate: 1000,
            start_frame: 0,
            looping: false,
            loop_region: None,
            release: None,
            producer,
            permit: StreamPermit::acquire(&count, 1).unwrap(),
        }
        .prepare()
        .unwrap(),
    );
    let mut stream = consumer.claim();
    for _ in 0..34 {
        assert_eq!(set.pump(1, false), 1);
    }
    let mut output = [0.0; 34];
    let result = stream.read_interleaved(&mut output, 34);
    assert_eq!(result.frames_read, 34);
    assert_eq!(result.status, StreamingReadStatus::Ended);
    assert_eq!(output, std::array::from_fn(|frame| frame as f32 / 34.0));
    assert_eq!(stream.underrun_frames(), 0);
}

#[test]
fn small_and_large_refills_match_buffered_duration_and_pcm() {
    for decode_frames in [128, 1024, 16_384] {
        for rate in [8_000, 44_100, 192_000] {
            let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
            let mut set = StreamSet::new(
                1,
                AudioDiagnostics::default(),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
            let consumer = configured_stream(&mut set, &count, decode_frames, rate);
            let mut stream = MixerEngine::new_from_config(&AudioMixerSettings::default());
            let mut buffer = MixerEngine::new_from_config(&AudioMixerSettings::default());
            for engine in [&mut stream, &mut buffer] {
                engine.prepare_render(RenderLimits::new(333, 1), 48_000).unwrap();
            }
            stream
                .apply_command(AudioCommand::PlayStream {
                    voice_id: AudioVoiceId::from_raw(1),
                    stream: consumer,
                    release: None,
                    start: VoiceStart::default(),
                })
                .unwrap();
            buffer
                .apply_command(AudioCommand::PlayVoice {
                    voice_id: AudioVoiceId::from_raw(1),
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
