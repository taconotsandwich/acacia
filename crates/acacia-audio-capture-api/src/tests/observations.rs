use super::*;
use crate::{RecordedAnalyzerBlock, RecordedStreamReadStatus, StreamTrace};
use acacia_audio_core::AudioMemory;

const ANALYZER: RecordedAnalyzerObservation = RecordedAnalyzerObservation {
    analyzer: u64::MAX - 1,
    event: RecordedAnalyzerEvent::Block(RecordedAnalyzerBlock {
        samples: 128,
        channels: 2,
        sample_rate: 48_000,
        dsp_sample: 1 << 36,
        reset: false,
    }),
};

fn capture_buffer(words: usize, memory: &AudioMemory) -> (Arc<Timeline>, Arc<InputCaptureBuffer>) {
    let timeline = Arc::new(Timeline::new(2, memory).unwrap());
    let buffer = InputCaptureBuffer::new(words * size_of::<u32>(), Arc::clone(&timeline), memory).unwrap();
    (timeline, Arc::new(buffer))
}

#[test]
fn snapshot_returns_stream_and_analyzer_observations_in_record_order() {
    let memory = AudioMemory::default();
    let (_, buffer) = capture_buffer(256, &memory);
    let stream = StreamTrace::capture(&buffer);
    let pcm = [0.5_f32, -0.25, 1.0];
    stream.record(RecordedStreamEvent::Pull {
        requested: 4,
        received: 3,
        status: RecordedStreamReadStatus::Flushed,
        changed: true,
        generation: (1 << 40) | 5,
        consumed: 99,
        ended: false,
        pcm_bits: &pcm[..],
    });
    buffer.record_analyzer(ANALYZER);
    stream.record(RecordedStreamEvent::Primed { value: true });
    let snapshot = buffer.snapshot();
    assert_eq!(
        snapshot.streams,
        [
            RecordedStreamObservation {
                stream: stream.id(),
                event: RecordedStreamEvent::Pull {
                    requested: 4,
                    received: 3,
                    status: RecordedStreamReadStatus::Flushed,
                    changed: true,
                    generation: (1 << 40) | 5,
                    consumed: 99,
                    ended: false,
                    pcm_bits: pcm.iter().map(|sample| sample.to_bits()).collect(),
                },
            },
            RecordedStreamObservation {
                stream: stream.id(),
                event: RecordedStreamEvent::Primed { value: true },
            },
        ]
    );
    assert_eq!(snapshot.analyzers, [ANALYZER]);
    assert_eq!(snapshot.bytes, (3 * HEADER_WORDS + pcm.len()) * size_of::<u32>());
    assert_eq!(snapshot.missed, 0);
    assert!(!snapshot.pending);
}

#[test]
fn an_observation_that_fills_the_buffer_exactly_is_kept_and_the_next_is_missed() {
    let memory = AudioMemory::default();
    let (_, buffer) = capture_buffer(HEADER_WORDS, &memory);
    buffer.record_analyzer(ANALYZER);
    buffer.record_analyzer(ANALYZER);
    let snapshot = buffer.snapshot();
    assert_eq!(snapshot.analyzers, [ANALYZER]);
    assert_eq!(snapshot.missed, 1);
    assert_eq!(snapshot.bytes, HEADER_WORDS * size_of::<u32>());
    assert!(!snapshot.pending);
}

#[test]
fn a_stopped_timeline_records_claims_and_in_flight_blocks_only() {
    let memory = AudioMemory::default();
    let (timeline, buffer) = capture_buffer(256, &memory);
    let stream = StreamTrace::capture(&buffer);
    timeline.stop();
    stream.record(RecordedStreamEvent::Primed { value: false });
    buffer.record_analyzer(ANALYZER);
    stream.record(RecordedStreamEvent::Claim {
        generation: 3,
        consumed: 7,
    });
    let snapshot = buffer.snapshot();
    assert_eq!(
        snapshot.streams,
        [RecordedStreamObservation {
            stream: stream.id(),
            event: RecordedStreamEvent::Claim {
                generation: 3,
                consumed: 7,
            },
        }]
    );
    assert!(snapshot.analyzers.is_empty());
    assert_eq!(snapshot.missed, 0);

    let (timeline, buffer) = capture_buffer(256, &memory);
    let index = timeline.claim().unwrap();
    timeline.stop();
    buffer.record_analyzer(ANALYZER);
    assert_eq!(buffer.snapshot().analyzers, [ANALYZER]);
    timeline.finish(
        index,
        crate::AudioRecordedRenderBlock {
            mixer: 1,
            render_block: 0,
            render_frame: 0,
            dsp_sample: 0,
            frames: 1,
            max_frames: 1,
            sample_rate: 48_000,
            channels: 1,
            paused: false,
        },
    );
    buffer.record_analyzer(ANALYZER);
    assert_eq!(buffer.snapshot().analyzers, [ANALYZER]);
}

#[test]
fn the_buffer_charges_its_words_to_recording_memory() {
    let memory = AudioMemory::default();
    let timeline = Arc::new(Timeline::new(0, &memory).unwrap());
    let recording = || {
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Recording))
            .reserved_bytes
    };
    let before = recording();
    let buffer = InputCaptureBuffer::new(4096, Arc::clone(&timeline), &memory).unwrap();
    let owner = acacia_audio_core::memory::arc_storage_bytes::<InputCaptureBuffer>();
    assert_eq!(recording() - before, (4096 + owner) as u64);
    drop(buffer);
    assert_eq!(recording(), before);
}
