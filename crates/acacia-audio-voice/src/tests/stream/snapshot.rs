use super::*;
use acacia_audio_capture_api::{RecordedStreamEvent, ReplayFailure, StreamReplay, StreamTrace};
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

fn saved(source: &StreamingVoiceSource) -> Vec<u8> {
    let snapshot = source.snapshot();
    let mut bytes = Vec::new();
    assert_eq!(snapshot.write(&mut bytes).unwrap(), snapshot.size().unwrap());
    bytes
}

#[test]
fn only_a_replaying_source_loads_a_stream_snapshot_and_only_its_own() {
    let memory = AudioMemory::default();
    let (_producer, consumer) = streaming_voice_with_latency(1000, 2, 8).unwrap();
    let mut source = consumer.claim();
    let bytes = saved(&source);
    assert!(source.load_snapshot(&bytes).is_err());
    let events: Vec<RecordedStreamEvent> = Vec::new();
    let replay = StreamReplay::new(
        DspBuffer::copy_from(&events, &memory).unwrap(),
        ReplayFailure::new(&memory).unwrap(),
        memory.reserve(AudioMemoryCategory::Recording, 0).unwrap(),
        memory.reserve(AudioMemoryCategory::Streams, 0).unwrap(),
    );
    source.capture_reads(StreamTrace::replay(1, Arc::new(replay)));
    source.load_snapshot(&bytes).unwrap();
    let mut renamed = bytes.clone();
    renamed[..4].copy_from_slice(b"STRN");
    assert!(source.load_snapshot(&renamed).is_err());
    let mut trailing = bytes;
    trailing.push(0);
    assert!(source.load_snapshot(&trailing).is_err());
}
