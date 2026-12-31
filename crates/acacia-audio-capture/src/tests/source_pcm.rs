//! A recorded PCM source becomes a clip within the sample budget.

use acacia_audio_core::{AudioClipData, AudioError, AudioMemory, AudioMemoryCategory};

use super::prepare;

/// 64 samples held twice while the vector moves into the shared clip.
const WORKING_BYTES: u64 = 2 * 64 * 4;

#[test]
fn a_recorded_source_needs_room_for_both_copies_while_it_moves() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), WORKING_BYTES - 4)
        .unwrap();
    assert!(matches!(
        prepare(vec![0.25; 64], 48_000, 2, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), WORKING_BYTES)
        .unwrap();
    let clip = prepare(vec![0.25; 64], 48_000, 2, &memory).unwrap();
    assert_eq!(clip.frames, 32);
    assert!(
        matches!(acacia_audio_core::engine::clip_data(&clip), AudioClipData::Buffer(samples) if samples.len() == 64)
    );
    assert_eq!(memory.samples().pcm_bytes, 64 * 4);
}
