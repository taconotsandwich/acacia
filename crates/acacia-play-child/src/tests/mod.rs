//! The child's unit tests.
//!
//! The command line and the manifest emission are the crate's unconditional
//! half, so their cases run in every configuration. The service loop and the
//! backend doubles it is driven against follow the feature that carries the
//! play backend, exactly as the code they cover does.

mod cli;
mod editor_declarations;
mod emit;

#[cfg(feature = "play-backend")]
mod backends;
#[cfg(feature = "play-backend")]
mod entry;
#[cfg(feature = "play-backend")]
mod serve;

#[cfg(feature = "play-backend")]
pub use backends::{DefaultOnlyBackend, RecordingBackend};
