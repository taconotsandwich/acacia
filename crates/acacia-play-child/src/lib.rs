//! The editor's play child: the process that statically links a project's Rust
//! scripts, publishes their manifests as JSON, and serves the
//! `PlayModeBackend` trait over a line-framed IPC protocol.
//!
//! The crate is a library with a thin binary on top, because a project's child
//! is generated code: one `main` that calls `acacia_play_child::main` with the
//! role and packages of the image (see [`PlayImage`]), plus the project's script
//! crates as dependencies. The scripts then land in the same
//! image as the registry that renders them, which is what makes the child the
//! one place a project's manifests are produced - it is the one process where
//! project code legitimately runs, and it loads no dylib to do it.
//!
//! The command line is one option wide (see [`Command`]): with no arguments the
//! child serves play mode over stdin and stdout, which is the contract the
//! editor's IPC backend spawns it under, and with `--emit-script-manifests
//! <path>` it writes the document and exits without serving.
//!
//! The two halves are compiled separately. The manifest half - [`Command`] and
//! [`emit`] - carries no engine at all. The service half - the `serve` loop, its
//! dispatch and `run` - arrives with the default `play-backend` feature,
//! which links the editor's runtime backend and builds the binary.

mod cli;
pub mod emit;

mod entry;
pub mod package_editors;
#[cfg(feature = "play-backend")]
mod play_loop;
#[cfg(feature = "play-backend")]
mod protocol;
#[cfg(feature = "play-backend")]
pub mod serve;

#[cfg(test)]
mod tests;

#[cfg(feature = "project-tests")]
pub use acacia_test_host::allocator::CountingAllocator as TestCountingAllocator;
pub use cli::{ArgError, Command, EMIT_SCRIPT_MANIFESTS, PROJECT_TESTS};
pub use emit::{EmitError, emit_script_manifests};
#[cfg(feature = "play-backend")]
pub use entry::run;
pub use entry::{PlayImage, main};

#[cfg(all(feature = "play-backend", any(test, feature = "benchmarks")))]
pub mod workloads;
