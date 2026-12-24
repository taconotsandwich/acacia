//! Play is the development host, so a `<video src="...">` naming a file the
//! project has not imported yet resolves -- inside the project directory and
//! nowhere else. A shipped player approves no root and reads none of them;
//! see `acacia_video::filesystem`.

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_editor_runtime::play_setup::{PlaySetup, PlaySetupHook};
use acacia_video::VideoState;
use acacia_video::engine::video_allow_filesystem_root;

const PROJECT_SOURCES: for<'a> fn(&mut App, &PlaySetup<'a>) -> Result<(), PlayError> = allow_project_sources;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PlaySetupHook(PROJECT_SOURCES));
}

/// Approve the project directory for the video sources Play reads.
fn allow_project_sources(app: &mut App, setup: &PlaySetup<'_>) -> Result<(), PlayError> {
    if let Some(mut video) = app.world.get_resource_mut::<VideoState>() {
        video_allow_filesystem_root(&mut video, setup.project_root);
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/play/mod.rs"]
mod tests;
