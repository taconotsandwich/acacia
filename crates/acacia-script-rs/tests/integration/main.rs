//! Rust scripts and their serialized data against what the managed side writes:
//! renamed fields, `#[serializable]` trees, and saves and options on a real store.
//!
//! The scripts this binary declares share its one script registry, so a test
//! that reads the registry finds its script by name rather than counting.

#![forbid(unsafe_code)]

mod former_names;
mod golden;
#[cfg(feature = "persistence")]
mod persistence_interop;
mod support;
mod tree_interop;
