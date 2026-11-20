pub(crate) use acacia_audio_device::ffi::concurrency_notices::{append, begin_poll, retain};

#[cfg(test)]
#[path = "../tests/ffi_concurrency_notices.rs"]
mod tests;
