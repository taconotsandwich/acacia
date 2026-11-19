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
mod entry;
#[cfg(all(unix, feature = "play-backend"))]
mod inspection;
#[cfg(feature = "play-backend")]
mod play_loop;
#[cfg(feature = "play-backend")]
mod serve;

#[cfg(feature = "play-backend")]
pub use backends::{DefaultOnlyBackend, RecordingBackend};
