//! Integration tests for `acacia-runtime`.

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
mod launch;
#[cfg(all(feature = "acacia-persistence", feature = "scripting-rs"))]
mod persistence_interop;
