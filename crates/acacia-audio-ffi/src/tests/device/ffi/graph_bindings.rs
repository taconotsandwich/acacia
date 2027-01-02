use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioMemory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::error_buffer::peek_last_error;

fn fixture() -> (u64, std::sync::Weak<AudioClip>) {
    let clip = AudioClip::buffered([0.25; 8].into(), 48_000, 1, 8, 8.0 / 48_000.0);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));
    let weak = Arc::downgrade(&handle.get().unwrap());
    (alloc_asset_handle(UntypedHandle::from_typed(&handle)), weak)
}

fn binding(key: &str, handle: u64) -> FfiAudioGraphClip {
    FfiAudioGraphClip {
        key: key.as_ptr(),
        key_length: key.len() as u32,
        handle,
    }
}

#[test]
fn binding_storage_borrows_keys_and_retains_resolved_assets() {
    let (handle, weak) = fixture();
    let key = "voice".repeat(100);
    let source = [binding(&key, handle)];
    let memory = AudioMemory::default();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut result = None;
    let operations = measure_memory_operations(|| {
        // SAFETY: the key outlives the result.
        result = Some(unsafe { clip_bindings(&source, &memory) }.unwrap());
    });
    let result = result.unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        operations.allocated_bytes - operations.deallocated_bytes,
        "{operations:?}"
    );
    assert_eq!(result.0[0].as_ref().unwrap().key.as_ptr(), key.as_ptr());
    release_asset_handle(handle).unwrap();
    assert!(weak.upgrade().is_some());
    assert!(resolve(&result, None, &key).is_some());
    assert!(resolve(&result, None, "missing").is_none());
    drop(result);
    assert!(weak.upgrade().is_none());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn binding_budget_and_invalid_inputs_roll_back_retained_assets() {
    let (handle, weak) = fixture();
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let source = [binding("voice", handle), binding("voice", handle)];
    assert!(matches!(
        // SAFETY: both keys are static literals.
        unsafe { clip_bindings(&source, &memory) },
        Err(StatusCode::PoolFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(weak.strong_count(), 1);
    memory.set_limit(None, u64::MAX).unwrap();
    assert!(matches!(
        // SAFETY: both keys are static literals.
        unsafe { clip_bindings(&source, &memory) },
        Err(StatusCode::InvalidArgument)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(weak.strong_count(), 1);
    let source = [binding("voice", handle), binding("other", u64::MAX)];
    assert!(matches!(
        // SAFETY: both keys are static literals.
        unsafe { clip_bindings(&source, &memory) },
        Err(StatusCode::InvalidArgument)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(weak.strong_count(), 1);
    release_asset_handle(handle).unwrap();
    assert!(weak.upgrade().is_none());
}

#[test]
fn binding_count_and_key_boundaries_reject_before_borrowing() {
    let memory = AudioMemory::default();
    let (handle, _) = fixture();
    // SAFETY: an empty slice holds no keys.
    assert!(unsafe { clip_bindings(&[], &memory) }.unwrap().0.is_empty());
    let source = vec![binding("voice", handle); 1025];
    assert!(matches!(
        // SAFETY: every key is a static literal.
        unsafe { clip_bindings(&source, &memory) },
        Err(StatusCode::InvalidArgument)
    ));
    for length in [0, 1, 4097] {
        let source = [FfiAudioGraphClip {
            key: std::ptr::null(),
            key_length: length,
            handle: 0,
        }];
        assert!(matches!(
            // SAFETY: a null key is rejected before any byte is read.
            unsafe { clip_bindings(&source, &memory) },
            Err(StatusCode::InvalidArgument)
        ));
    }
    for bytes in [b"\0".as_slice(), &[0xff], b""] {
        let source = [FfiAudioGraphClip {
            key: bytes.as_ptr(),
            key_length: bytes.len() as u32,
            handle,
        }];
        assert!(matches!(
            // SAFETY: the key points to `bytes` for its length.
            unsafe { clip_bindings(&source, &memory) },
            Err(StatusCode::InvalidArgument)
        ));
    }
    let key = "x".repeat(4097);
    let source = [binding(&key, handle)];
    assert!(matches!(
        // SAFETY: the key outlives the call.
        unsafe { clip_bindings(&source, &memory) },
        Err(StatusCode::InvalidArgument)
    ));
    let source = [binding(&key[..4096], handle)];
    // SAFETY: the key outlives the result.
    drop(unsafe { clip_bindings(&source, &memory) }.unwrap());
    release_asset_handle(handle).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn graph_bytes_outside_the_size_bounds_are_refused_before_parsing() {
    let bounds = "graph binary data must contain 1..=4194304 bytes";
    for bytes in [Vec::new(), vec![0; MAX_GRAPH_BYTES + 1]] {
        assert!(matches!(decode(&bytes), Err(StatusCode::InvalidArgument)));
        assert_eq!(peek_last_error(), bounds, "{} bytes", bytes.len());
    }
    assert!(matches!(decode(&[0]), Err(StatusCode::InvalidArgument)));
    assert_ne!(
        peek_last_error(),
        bounds,
        "one byte is in bounds and reaches the parser"
    );
}
