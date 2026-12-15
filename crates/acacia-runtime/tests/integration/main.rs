//! Integration tests for `acacia-runtime`.

#![forbid(unsafe_code)]

#[cfg(all(feature = "acacia-persistence", feature = "scripting-rs"))]
mod persistence_interop;
