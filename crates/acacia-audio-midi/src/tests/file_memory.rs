use super::*;
use crate::file::timeline::recording::{BorrowedTimeline, RecordedTimeline};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn source(tracks: usize, notes: usize) -> Vec<u8> {
    let mut track = vec![0, 0xff, 1, 4, b't', b'e', b'x', b't'];
    for _ in 0..notes {
        track.extend_from_slice(&[1, 0x90, 60, 127]);
    }
    track.extend_from_slice(&[0, 0xf0, 2, 1, 0xf7, 1, 0xff, 0x2f, 0]);
    smf(1, 96, &vec![track.as_slice(); tracks])
}

#[test]
fn file_memory_covers_allocations_and_follows_final_timeline_owner() {
    for (tracks, notes) in [(1, 1), (3, 128), (64, 4)] {
        let bytes = source(tracks, notes);
        let memory = AudioMemory::default();
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        let mut file = None;
        let allocations = measure_memory_operations(|| {
            file = Some(MidiFile::parse(&memory, &bytes, Default::default()).unwrap());
        });
        let file_bytes = memory.usage(None).reserved_bytes;
        assert_eq!(file_bytes, allocations.allocated_bytes - allocations.deallocated_bytes);
        assert!(memory.usage(None).peak_bytes >= allocations.peak_live_bytes);
        let file = file.unwrap();
        let mut timeline = None;
        let allocations = measure_memory_operations(|| {
            timeline = Some(file.create_timeline(0, 48_000).unwrap());
        });
        let total = memory.usage(None).reserved_bytes;
        assert_eq!(
            total - file_bytes,
            allocations.allocated_bytes - allocations.deallocated_bytes
        );
        let timeline = timeline.unwrap();
        let mut copies = None;
        let allocations = measure_memory_operations(|| {
            copies = Some((file.clone(), timeline.clone()));
        });
        assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
        drop((file, timeline));
        let (file, timeline) = copies.unwrap();
        drop(file);
        assert_eq!(memory.usage(None).reserved_bytes, total);
        assert_eq!(timeline.event_count(), tracks * (notes + 3));
        drop(timeline);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn file_memory_rejects_before_allocation_and_rolls_back_partial_tracks() {
    let bytes = source(3, 16);
    let memory = AudioMemory::default();
    let file = MidiFile::parse(&memory, &bytes, Default::default()).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    drop(file);
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        memory.set_limit(category, 0).unwrap();
        let allocations = measure_memory_operations(|| {
            assert!(matches!(
                MidiFile::parse(&memory, &bytes, Default::default()),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
        memory.set_limit(category, retained - 1).unwrap();
        assert!(matches!(
            MidiFile::parse(&memory, &bytes, Default::default()),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(category, retained).unwrap();
        let file = MidiFile::parse(&memory, &bytes, Default::default()).unwrap();
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        let allocations = measure_memory_operations(|| {
            assert!(matches!(
                file.create_timeline(0, 48_000),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
        assert_eq!(crate::engine::file_tracks(&file).len(), 3);
        drop(file);
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let malformed = smf(1, 96, &[&[0, 0xff, 0x2f, 0], &[0, 0x90, 60, 127]]);
    assert!(MidiFile::parse(&memory, &malformed, Default::default()).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn file_timeline_overflow_releases_its_storage_and_preserves_file() {
    let memory = AudioMemory::default();
    let bytes = smf(
        0,
        1,
        &[&[
            0, 0xff, 0x51, 3, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 0xff, 0x2f, 0,
        ]],
    );
    let file = MidiFile::parse(&memory, &bytes, Default::default()).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(file.create_timeline(0, u32::MAX).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(file.create_timeline(0, 48_000).unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
}

#[test]
fn file_replay_admits_encoding_file_and_timeline_and_cleans_up_failures() {
    let original = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &source(3, 16),
        MidiFileOptions::default(),
    )
    .unwrap()
    .create_timeline(0, 48_000)
    .unwrap();
    let saved = serde_json::to_value(BorrowedTimeline::capture(&original)).unwrap();
    let memory = AudioMemory::default();
    let prepare = || serde_json::from_value::<RecordedTimeline>(saved.clone()).unwrap();
    let restored = prepare().prepare(&memory).unwrap();
    assert_eq!(restored.event_count(), original.event_count());
    assert_eq!(restored.duration_frames(), original.duration_frames());
    let usage = memory.usage(None);
    assert!(usage.peak_bytes > usage.reserved_bytes);
    drop(restored);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    for limit in [0, 14, usage.peak_bytes - 1] {
        memory.set_limit(None, limit).unwrap();
        assert!(matches!(
            prepare().prepare(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(None, usage.peak_bytes).unwrap();
    drop(prepare().prepare(&memory).unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut invalid = saved;
    invalid["tracks"][1]["events"][0]["kind"]["Meta"]["kind"] = serde_json::json!(128);
    let recorded: RecordedTimeline = serde_json::from_value(invalid).unwrap();
    assert!(recorded.prepare(&memory).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
