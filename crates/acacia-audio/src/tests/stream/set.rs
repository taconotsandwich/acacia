use super::*;

#[path = "set/buffers.rs"]
mod buffers;
#[path = "set/loops.rs"]
mod loops;
#[path = "set/playhead.rs"]
mod playhead;
use crate::test_allocation::measure_memory_operations;
use crate::voice::stream::{
    StreamingReadStatus, StreamingVoiceConsumer, streaming_voice_with_latency,
};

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
    count: &Arc<AtomicUsize>,
    frames: usize,
    rate: u32,
    output_rate: u32,
    looping: bool,
    start_frame: u64,
) -> StreamingVoiceConsumer {
    let (producer, consumer) = streaming_voice_with_latency(output_rate, 1, 100).unwrap();
    let permit = StreamPermit::acquire(count, 1).unwrap();
    set.open(StreamRequest {
        restart: None,
        decode_frames: 1024,
        source: source(frames, rate),
        codec: AudioCodec::Wav,
        source_rate: rate,
        start_frame,
        looping,
        loop_region: None,
        release: None,
        producer,
        permit,
    });
    consumer
}

#[test]
fn refill_preserves_fractional_phase_and_exact_duration_across_chunks() {
    for (source_rate, output_rate) in [(44_100, 48_000), (48_000, 44_100), (8_000, 48_000)] {
        let mut set = StreamSet::new(1, AudioDiagnostics::default());
        let count = Arc::new(AtomicUsize::new(0));
        let consumer = enqueue(&mut set, &count, 4_096, source_rate, output_rate, false, 0);
        let mut source = consumer.claim();
        let mut output = Vec::new();
        let mut ended = false;
        for _ in 0..1_000 {
            set.pump(257);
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
        let expected = (4096.0 * f64::from(output_rate) / f64::from(source_rate)).ceil() as usize;
        assert_eq!(output.len(), expected);
        for (frame, sample) in output.iter().enumerate() {
            let position =
                (frame as f64 * f64::from(source_rate) / f64::from(output_rate)).min(4095.0);
            assert!(sample.is_finite());
            if !(64.0..4032.0).contains(&position) {
                continue;
            }
            assert!(
                (*sample - position as f32 / 4096.0).abs() < 1e-5,
                "frame {frame}"
            );
        }
        let maximum_step = 4.0 * source_rate as f32 / output_rate as f32 / 4096.0;
        assert!(
            output
                .windows(2)
                .all(|pair| (pair[1] - pair[0]).abs() < maximum_step)
        );
        drop(source);
        set.pump(0);
        assert!(set.is_empty());
        assert_eq!(count.load(Ordering::Acquire), 0);
    }
}

#[test]
fn looping_seeks_on_worker_and_releases_capacity_after_consumer_drop() {
    let mut set = StreamSet::new(1, AudioDiagnostics::default());
    let count = Arc::new(AtomicUsize::new(0));
    let consumer = enqueue(&mut set, &count, 100, 1_000, 1_000, true, 75);
    assert!(StreamPermit::acquire(&count, 1).is_err());
    let mut source = consumer.claim();
    let mut output = Vec::new();
    for _ in 0..10 {
        set.pump(1_024);
        let mut buffer = [0.0; 50];
        let read = source.read_interleaved(&mut buffer, 50);
        assert_ne!(read.status, StreamingReadStatus::Ended);
        output.extend_from_slice(&buffer[..read.frames_read]);
    }
    for (frame, sample) in output.iter().enumerate() {
        assert!((*sample - ((frame + 75) % 100) as f32 / 100.0).abs() < 1e-6);
    }
    drop(source);
    set.pump(0);
    assert!(StreamPermit::acquire(&count, 1).is_ok());
}

#[test]
fn short_and_empty_streams_finish_without_waiting_for_the_priming_threshold() {
    for frames in [0, 4] {
        let mut set = StreamSet::new(1, AudioDiagnostics::default());
        let count = Arc::new(AtomicUsize::new(0));
        let consumer = enqueue(&mut set, &count, frames, 48_000, 48_000, false, 0);
        let mut source = consumer.claim();
        set.pump(1_024);
        let mut buffer = [0.0; 16];
        let read = source.read_interleaved(&mut buffer, 16);
        assert_eq!(read.frames_read, frames);
        assert_eq!(read.status, StreamingReadStatus::Ended);
        assert_eq!(source.underrun_frames(), 0);
    }
}
