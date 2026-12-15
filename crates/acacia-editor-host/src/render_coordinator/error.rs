use std::time::Duration;

use super::NO_WORLD_VIEW;
use crate::world_view::WorldViewError;

#[derive(Debug, thiserror::Error)]
pub enum RenderCoordinatorError {
    #[error("{NO_WORLD_VIEW}")]
    Unavailable,

    #[error(transparent)]
    WorldView(#[from] WorldViewError),

    #[error("reflect reload failed: {0}")]
    ReflectReload(#[source] WorldViewError),

    #[error("reflect game view reload failed: {0}")]
    ReflectGameViewReload(#[source] WorldViewError),

    #[error("step viewport snapshot apply failed: {0}")]
    ApplyPlaySnapshot(#[source] WorldViewError),

    #[error("enter-play viewport seed failed: {0}")]
    SeedPlayWorld(#[source] WorldViewError),

    #[error("exit-play reload failed: {0}")]
    RestorePlayViewport(#[source] WorldViewError),

    #[error("exit-play game view reload failed: {0}")]
    RestorePlayGameView(#[source] WorldViewError),

    #[error("game view reload failed: {0}")]
    GameViewReload(#[source] WorldViewError),

    #[error(transparent)]
    SerializeWorld(#[from] acacia_editor::state::EditorStateError),

    #[error("reflect serialize failed: {0}")]
    ReflectSerialize(#[source] acacia_editor::state::EditorStateError),

    #[error("game view serialize failed: {0}")]
    GameViewSerialize(#[source] acacia_editor::state::EditorStateError),

    #[error(transparent)]
    PlaySession(#[from] acacia_editor::session::SessionPlayError),

    #[error("the play session draws no frames for the Game View to show")]
    PlayDrawsNoFrames,

    #[error("play stopped before it presented a frame")]
    PlayStoppedBeforeFrame,

    #[error("the Game View cannot show the play session's frames")]
    GameViewCannotShowFrames,

    #[error("play presented no {width}x{height} frame within {timeout:?}")]
    PlayFrameTimeout {
        width: u32,
        height: u32,
        timeout: Duration,
    },

    #[error("{0}")]
    FrameOverride(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl RenderCoordinatorError {
    pub fn frame_override(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::FrameOverride(Box::new(error))
    }
}
