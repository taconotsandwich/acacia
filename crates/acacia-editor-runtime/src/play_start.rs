//! What an engine package starts in a Play session.

use std::path::Path;

use acacia_app::App;

/// What a package starts in a Play session once the authored settings are in
/// and before the world loads, for a project that enables the package. A
/// package's editor runtime crate adds its own here, so the play child starts
/// what the package needs by carrying the crate.
pub struct PlayStart {
    /// The engine package whose projects this runs for.
    pub package: &'static str,
    /// Start the package in the session's app, for the project at the path.
    pub start: fn(&mut App, &Path),
}

/// The starts of the packages linked into this play child.
#[linkme::distributed_slice]
pub static PLAY_STARTS: [PlayStart];
