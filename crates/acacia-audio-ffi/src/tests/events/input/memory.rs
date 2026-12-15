use super::*;

#[test]
fn input_open_rejects_unknown_and_released_memory_without_writing_a_session() {
    use crate::device::{input::acacia_audio_input_open, memory::acacia_audio_memory_release};
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    let memory = InputMemoryHandle::new();
    let handle = memory.0;
    assert_eq!(acacia_audio_memory_release(handle), StatusCode::Ok);
    std::mem::forget(memory);
    for handle in [0, handle] {
        let mut session = 99;
        // SAFETY: a null device with length 0 reads nothing.
        let status = unsafe {
            acacia_audio_input_open(
                handle,
                std::ptr::null(),
                0,
                1,
                -1,
                48_000,
                500,
                0,
                0,
                0,
                0,
                Out::from(&mut session),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(session, 99);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "unknown or released audio memory handle"
        );
    }
}

#[test]
fn memory_and_midi_handles_reject_double_release_and_stale_generations() {
    use crate::device::memory::{acacia_audio_memory_create, acacia_audio_memory_release};
    use crate::device::midi::{acacia_audio_midi_decoder_create, acacia_audio_midi_release};
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;

    let mut first = 0_u64;
    assert_eq!(acacia_audio_memory_create(Out::from(&mut first)), StatusCode::Ok);
    assert_ne!(first, 0);
    assert_eq!(acacia_audio_memory_release(first), StatusCode::Ok);
    assert_eq!(acacia_audio_memory_release(first), StatusCode::InvalidArgument);
    let mut second = 0_u64;
    assert_eq!(acacia_audio_memory_create(Out::from(&mut second)), StatusCode::Ok);
    assert_ne!(second, first);
    assert_eq!(acacia_audio_memory_release(first), StatusCode::InvalidArgument);
    assert_eq!(acacia_audio_memory_release(second), StatusCode::Ok);

    let mut dec_first = 0_u64;
    assert_eq!(
        acacia_audio_midi_decoder_create(256, Out::from(&mut dec_first)),
        StatusCode::Ok
    );
    assert_ne!(dec_first, 0);
    assert_eq!(acacia_audio_midi_release(dec_first), StatusCode::Ok);
    assert_eq!(acacia_audio_midi_release(dec_first), StatusCode::InvalidArgument);
    let mut dec_second = 0_u64;
    assert_eq!(
        acacia_audio_midi_decoder_create(256, Out::from(&mut dec_second)),
        StatusCode::Ok
    );
    assert_ne!(dec_second, dec_first);
    assert_eq!(acacia_audio_midi_release(dec_first), StatusCode::InvalidArgument);
    assert_eq!(acacia_audio_midi_release(dec_second), StatusCode::Ok);
}
