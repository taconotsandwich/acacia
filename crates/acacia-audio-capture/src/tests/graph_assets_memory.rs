use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn clip() -> RecordedGraphClip {
    RecordedGraphClip {
        metadata: AudioClipMetadata {
            cues: vec![acacia_audio_core::AudioCue {
                label: "recorded cue".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        data: RecordedGraphAsset::Buffer {
            samples: vec![0.25; 32],
        },
        sample_rate: 48_000,
        channels: 1,
        frames: 32,
        duration: 32.0 / 48_000.0,
    }
}

#[test]
fn replay_clip_retains_sample_metadata_and_owner_budgets_independently() {
    let memory = AudioMemory::default();
    let source = clip().prepare(&memory).unwrap();
    assert_eq!(memory.samples().pcm_bytes, 128);
    let total = memory.usage(None).reserved_bytes;
    assert!(
        total
            > 128
                + acacia_audio_core::engine::clip_metadata(&source)
                    .storage_bytes()
                    .unwrap()
    );
    let metadata = Arc::clone(acacia_audio_core::engine::clip_metadata(&source));
    let external = Arc::clone(&source);
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, total);
    drop(external);
    assert_eq!(memory.samples().resident_bytes(), 0);
    assert!(memory.usage(None).reserved_bytes >= metadata.storage_bytes().unwrap());
    drop(metadata);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_clip_quota_refusal_releases_every_prepared_owner() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let source = clip();
    let operations = measure_memory_operations(|| {
        assert!(matches!(source.prepare(&memory), Err(AudioError::MemoryBudget { .. })));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    memory.set_limit(Some(AudioMemoryCategory::Samples), 127).unwrap();
    assert!(matches!(clip().prepare(&memory), Err(AudioError::MemoryBudget { .. })));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_stream_asset_budgets_its_format_without_opening_a_source() {
    let memory = AudioMemory::default();
    let mut recorded = clip();
    recorded.data = RecordedGraphAsset::Streaming { codec: AudioCodec::Wav };
    let source = recorded.prepare(&memory).unwrap();
    assert!(matches!(
        acacia_audio_core::engine::clip_data(&source),
        AudioClipData::Streaming { path, encoded: None, .. } if path.as_os_str().is_empty()
    ));
    assert_eq!(memory.samples().resident_bytes(), 0);
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_node_pcm_admission_rolls_back_and_outlives_its_stream_format() {
    let memory = AudioMemory::default();
    let mut recorded = clip();
    recorded.data = RecordedGraphAsset::Streaming { codec: AudioCodec::Wav };
    let format = recorded.prepare(&memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let mut streams =
        crate::stream::StreamReplayRegistry::new(&[], vec![], None, &acacia_audio_core::AudioMemory::default())
            .unwrap();
    memory.set_limit(Some(AudioMemoryCategory::Samples), 127).unwrap();
    assert!(matches!(
        RecordedGraphClipSource::Buffer {
            samples: vec![0.25; 32]
        }
        .prepare(&mut streams, &format, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(Some(AudioMemoryCategory::Samples), u64::MAX).unwrap();
    let source = RecordedGraphClipSource::Buffer {
        samples: vec![0.25; 32],
    }
    .prepare(&mut streams, &format, &memory)
    .unwrap();
    drop(format);
    assert_eq!(memory.samples().pcm_bytes, 128);
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
