use super::*;
use crate::memory::AudioMemoryInternal;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};

#[test]
fn error_text_is_charged_to_its_owner_category_until_it_drops() {
    let memory = AudioMemory::default();
    let owner = memory.reserve(AudioMemoryCategory::Streams, 16).unwrap();
    let error = AudioError::InvalidBus("sfx".into());
    let expected = error.to_string();
    let (text, storage) = message(&error, &owner, "fallback");
    assert!(matches!(&text, Cow::Owned(owned) if *owned == expected));
    assert!(storage.is_some());
    let streams = memory.usage(Some(AudioMemoryCategory::Streams)).reserved_bytes;
    assert_eq!(streams, 16 + expected.len() as u64);
    drop(storage);
    assert_eq!(memory.usage(Some(AudioMemoryCategory::Streams)).reserved_bytes, 16);
}

#[test]
fn refused_error_text_falls_back_without_holding_storage() {
    let memory = AudioMemory::default();
    let owner = memory.reserve(AudioMemoryCategory::Streams, 16).unwrap();
    let error = AudioError::InvalidBus("sfx".into());
    let limit = 16 + error.to_string().len() as u64 - 1;
    memory.set_limit(Some(AudioMemoryCategory::Streams), limit).unwrap();
    let (text, storage) = message(&error, &owner, "fallback");
    assert!(matches!(text, Cow::Borrowed("fallback")));
    assert!(storage.is_none());
    assert_eq!(memory.usage(Some(AudioMemoryCategory::Streams)).reserved_bytes, 16);
    memory.set_limit(Some(AudioMemoryCategory::Streams), limit + 1).unwrap();
    let (text, storage) = message(&error, &owner, "fallback");
    assert_eq!(text, error.to_string());
    assert!(storage.is_some());
}
