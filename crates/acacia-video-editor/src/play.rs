//! Play is the development host, so a `<video src="...">` naming a file the
//! project has not imported yet resolves -- inside the project directory and
//! nowhere else. A shipped player approves no root and reads none of them;
//! see `acacia_video::filesystem`.

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_editor_runtime::play_setup::{PLAY_SETUP_HOOKS, PlaySetup};
use acacia_video::VideoState;

#[linkme::distributed_slice(PLAY_SETUP_HOOKS)]
static PROJECT_SOURCES: fn(&mut App, &PlaySetup<'_>) -> Result<(), PlayError> =
    allow_project_sources;

/// Approve the project directory for the video sources Play reads.
fn allow_project_sources(app: &mut App, setup: &PlaySetup<'_>) -> Result<(), PlayError> {
    if let Some(video) = app.world.get_resource_mut::<VideoState>() {
        video.allow_filesystem_root(setup.project_root);
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/play/mod.rs"]
mod tests;
