use super::*;
use acacia_audio_ffi::ffi_types::FfiAudioMemoryUsage;

const BLANK_USAGE: FfiAudioMemoryUsage = FfiAudioMemoryUsage {
    limit_bytes: 0,
    reserved_bytes: 0,
    peak_bytes: 0,
    rejected_allocations: 0,
};

fn usage(memory: u64, category: i32) -> u64 {
    let (status, value) = kept(BLANK_USAGE, |out| {
        acacia_audio_memory_usage(memory, category, out)
    });
    assert_eq!(status, StatusCode::Ok);
    value.reserved_bytes
}

/// Builds a bank in `memory` from the DLS fixture or from `source`.
fn build(memory: u64, import: bool, source: &Sample, out: Out<'_, u64>) -> StatusCode {
    if import {
        let bytes = dls::simple();
        // SAFETY: `bytes` is a live slice of the length passed with it.
        unsafe {
            acacia_audio_midi_bank_from_dls(memory, bytes.as_ptr(), bytes.len() as u32, None, out)
        }
    } else {
        let definitions = [instrument()];
        let regions = [region()];
        // SAFETY: each array is one live value and the names are null with
        // zero length.
        unsafe {
            acacia_audio_midi_bank_create(
                memory,
                &source.0,
                1,
                definitions.as_ptr(),
                1,
                regions.as_ptr(),
                1,
                ptr::null(),
                0,
                None,
                out,
            )
        }
    }
}

#[test]
fn midi_bank_memory_handles_admit_both_constructors_and_preserve_exported_samples() {
    for import in [false, true] {
        let memory = independent_memory();
        let source = sample();
        assert_eq!(
            acacia_audio_set_memory_limit(memory.0, 4, 0),
            StatusCode::Ok
        );
        let unavailable = import && !cfg!(feature = "wav");
        let (code, handle) = kept(99, |out| build(memory.0, import, &source, out));
        if unavailable {
            assert_dls_unavailable(code, handle);
        } else {
            assert_eq!((code, handle), (StatusCode::PoolFull, 99));
        }
        assert_eq!(usage(memory.0, -1), 0);
        assert_eq!(
            acacia_audio_set_memory_limit(memory.0, 4, u64::MAX),
            StatusCode::Ok
        );
        let (code, id) = kept(99, |out| build(memory.0, import, &source, out));
        if unavailable {
            assert_dls_unavailable(code, id);
            assert_eq!(usage(memory.0, -1), 0);
            continue;
        }
        assert_eq!(code, StatusCode::Ok);
        let bank = Bank(id);
        let exported = bank_sample(bank.0, 0);
        let pcm = if import { 16 } else { 32 };
        assert_eq!(usage(memory.0, 0), pcm);
        let bank_storage = usage(memory.0, 4);
        assert!(bank_storage > 0);
        drop(source);
        drop(bank);
        let sample_records = usage(memory.0, 4);
        assert!(sample_records > 0 && sample_records < bank_storage);
        assert_eq!(usage(memory.0, 0), pcm);
        drop(exported);
        assert_eq!(usage(memory.0, -1), 0);
    }
}
