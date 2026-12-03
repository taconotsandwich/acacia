use super::*;

fn payload() -> (&'static str, u32, [f32; 2], Vec<bool>) {
    ("capture", 42, [1.5, -2.0], vec![true, false, true])
}

#[test]
fn encoded_size_counts_the_serialized_bytes_up_to_the_limit() {
    let expected = serde_json::to_vec(&payload()).unwrap().len();
    assert_eq!(encoded_size(&payload(), usize::MAX), Some(expected));
    assert_eq!(encoded_size(&payload(), expected), Some(expected));
    assert_eq!(encoded_size(&payload(), expected - 1), None);
    assert_eq!(encoded_size(&payload(), 0), None);
}

#[test]
fn encoded_payloads_match_serde_json_and_charge_recording_memory() {
    let memory = AudioMemory::default();
    let expected = serde_json::to_vec(&payload()).unwrap();
    let storage = JsonStorage::encode(&payload(), expected.len(), &memory).unwrap();
    assert_eq!(storage.as_slice(), expected.as_slice());
    let recording = || memory.usage(Some(AudioMemoryCategory::Recording)).reserved_bytes;
    assert_eq!(recording(), expected.len() as u64);
    drop(storage);
    assert_eq!(recording(), 0);
}

#[test]
fn payloads_past_their_limit_or_budget_are_refused() {
    let memory = AudioMemory::default();
    let length = serde_json::to_vec(&payload()).unwrap().len();
    assert!(matches!(
        JsonStorage::encode(&payload(), length - 1, &memory),
        Err(AudioError::InvalidParameter { .. })
    ));
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), length as u64 - 1)
        .unwrap();
    assert!(matches!(
        JsonStorage::encode(&payload(), usize::MAX, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), length as u64)
        .unwrap();
    assert_eq!(
        JsonStorage::encode(&payload(), usize::MAX, &memory)
            .unwrap()
            .as_slice()
            .len(),
        length
    );
}

#[cfg(feature = "script-bridge")]
#[test]
fn copied_payloads_keep_their_bytes_and_charge_recording_memory() {
    let memory = AudioMemory::default();
    let storage = JsonStorage::copy_from(b"[1,2]", &memory).unwrap();
    assert_eq!(storage.as_slice(), b"[1,2]");
    assert_eq!(memory.usage(Some(AudioMemoryCategory::Recording)).reserved_bytes, 5);
    memory.set_limit(Some(AudioMemoryCategory::Recording), 5).unwrap();
    assert!(JsonStorage::copy_from(b"x", &memory).is_err());
}
