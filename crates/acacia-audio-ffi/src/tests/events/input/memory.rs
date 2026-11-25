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
