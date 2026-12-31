use super::*;

#[path = "set/bursts.rs"]
mod bursts;
#[path = "set/memory.rs"]
mod memory;
#[path = "set/profile.rs"]
mod profile;
#[path = "set/reconfigure.rs"]
mod reconfigure;
use crate::voice::stream::{StreamingReadStatus, StreamingVoiceConsumer, streaming_voice_with_latency};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn source(frames: usize, rate: u32) -> StreamSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
    for frame in 0..frames {
        writer.write_sample(frame as f32 / frames as f32).unwrap();
    }
    writer.finalize().unwrap();
    StreamSource::Bytes(bytes.into_inner().into())
}

fn enqueue(
    set: &mut StreamSet,
    count: &Arc<StreamCounter>,
    frames: usize,
    rate: u32,
    looping: bool,
    start_frame: u64,
) -> StreamingVoiceConsumer {
    let (producer, consumer) = streaming_voice_with_latency(rate, 1, 100).unwrap();
    let permit = StreamPermit::acquire(count, 1).unwrap();
    set.open(
        StreamRequest {
            restart: None,
            buffers: acacia_audio_codec::stream::buffers::AudioStreamBufferOptions {
                decode_frames: 1024,
                ..Default::default()
            },
            source: source(frames, rate),
            codec: AudioCodec::Wav,
            source_rate: rate,
            start_frame,
            looping,
            loop_region: None,
            release: None,
            producer,
            permit,
        }
        .prepare()
        .unwrap(),
    );
    consumer
}

fn configured_stream(
    set: &mut StreamSet,
    count: &Arc<StreamCounter>,
    decode_frames: usize,
    rate: u32,
) -> StreamingVoiceConsumer {
    let (producer, consumer) = streaming_voice_with_latency(rate, 1, 1000).unwrap();
    set.open(
        StreamRequest {
            restart: None,
            buffers: acacia_audio_codec::stream::buffers::AudioStreamBufferOptions {
                decode_frames: decode_frames as u32,
                ..Default::default()
            },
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
fn refill_preserves_native_frames_across_partial_reads() {
    for source_rate in [8_000, 44_100, 48_000, 192_000] {
        let mut set = StreamSet::new(
            1,
            AudioDiagnostics::default(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
        let consumer = enqueue(&mut set, &count, 4_096, source_rate, false, 0);
        assert_eq!(consumer.monitor().sample_rate(), source_rate);
        let mut source = consumer.claim();
        let mut output = Vec::new();
        let mut ended = false;
        for _ in 0..1_000 {
            set.pump(257, false);
            let mut buffer = [0.0; 113];
            let mut read = None;
            let operations = measure_memory_operations(|| {
                read = Some(source.read_interleaved(&mut buffer, 113));
            });
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);
            let read = read.unwrap();
            output.extend_from_slice(&buffer[..read.frames_read]);
            if read.status == StreamingReadStatus::Ended {
                ended = true;
                break;
            }
        }
        assert!(ended);
        assert_eq!(output.len(), 4096);
        for (frame, sample) in output.iter().enumerate() {
            assert_eq!(*sample, frame as f32 / 4096.0, "frame {frame}");
        }
        drop(source);
        set.pump(0, false);
        assert!(set.is_empty());
        assert_eq!(count.load(Ordering::Acquire), 0);
    }
}

#[test]
fn looping_seeks_on_worker_and_releases_capacity_after_consumer_drop() {
    let mut set = StreamSet::new(
        1,
        AudioDiagnostics::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let consumer = enqueue(&mut set, &count, 100, 1_000, true, 75);
    assert!(StreamPermit::acquire(&count, 1).is_err());
    let mut source = consumer.claim();
    let mut output = Vec::new();
    for _ in 0..10 {
        set.pump(1_024, false);
        let mut buffer = [0.0; 50];
        let read = source.read_interleaved(&mut buffer, 50);
        assert_ne!(read.status, StreamingReadStatus::Ended);
        output.extend_from_slice(&buffer[..read.frames_read]);
    }
    for (frame, sample) in output.iter().enumerate() {
        assert!((*sample - ((frame + 75) % 100) as f32 / 100.0).abs() < 1e-6);
    }
    drop(source);
    set.pump(0, false);
    assert!(StreamPermit::acquire(&count, 1).is_ok());
}

#[test]
fn short_and_empty_streams_finish_without_waiting_for_the_priming_threshold() {
    for frames in [0, 4] {
        let mut set = StreamSet::new(
            1,
            AudioDiagnostics::default(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
        let consumer = enqueue(&mut set, &count, frames, 48_000, false, 0);
        let mut source = consumer.claim();
        set.pump(1_024, false);
        let mut buffer = [0.0; 16];
        let read = source.read_interleaved(&mut buffer, 16);
        assert_eq!(read.frames_read, frames);
        assert_eq!(read.status, StreamingReadStatus::Ended);
        assert_eq!(source.underrun_frames(), 0);
    }
}
