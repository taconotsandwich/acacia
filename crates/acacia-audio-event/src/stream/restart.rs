#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "../tests/stream/restart.rs"]
mod tests;
