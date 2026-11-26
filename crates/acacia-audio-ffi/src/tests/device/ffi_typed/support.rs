use crate::device::memory::acacia_audio_memory_from_runtime;
use crate::device::memory::acacia_audio_memory_release;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{Out, out_value};

pub struct MemoryHandle(pub u64);
impl Drop for MemoryHandle {
    fn drop(&mut self) {
        assert_eq!(acacia_audio_memory_release(self.0), StatusCode::Ok);
    }
}

pub fn written<T: Copy + Default>(
    export: impl FnOnce(Out<'_, T>) -> StatusCode,
) -> Result<T, StatusCode> {
    match out_value(export) {
        (StatusCode::Ok, value) => Ok(value),
        (status, _) => Err(status),
    }
}

pub fn runtime_memory() -> MemoryHandle {
    MemoryHandle(written(|out| acacia_audio_memory_from_runtime(out)).unwrap())
}

pub fn kept<T: Copy>(before: T, export: impl FnOnce(Out<'_, T>) -> StatusCode) -> (StatusCode, T) {
    let mut out = before;
    let status = export(Out::from(&mut out));
    (status, out)
}
