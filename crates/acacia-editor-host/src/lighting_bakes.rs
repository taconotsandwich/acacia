//! The lighting bakes of the package that bakes lighting: background jobs
//! the editor starts, cancels, ticks and shuts down with its other
//! background work. No package registered means lighting is not baked.

use acacia_editor::session::{EditorJobId, EditorRefreshHint, EditorSession};
use acacia_editor_protocol::routes::LightingBakeAction;

use crate::render_coordinator::{RenderCoordinator, RenderCoordinatorError};

#[derive(Debug, thiserror::Error)]
pub enum LightingBakeError {
    #[error("Background work is shut down.")]
    BackgroundShutDown,

    #[error("Enable the rendering3d package before baking lighting.")]
    PackageDisabled,

    #[error("A lighting bake is already running.")]
    AlreadyRunning,

    #[error("The world has no enabled reflection probes.")]
    NoReflectionProbes,

    #[error("{0}")]
    Input(#[source] Box<dyn std::error::Error + Send + Sync>),

    #[error(transparent)]
    Render(#[from] RenderCoordinatorError),

    #[error("The viewport renderer is not ready to bake reflection probes.")]
    ViewportNotReady,

    #[error("{0}")]
    ReflectionRequest(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl LightingBakeError {
    pub fn input(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Input(Box::new(error))
    }

    pub fn reflection_request(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::ReflectionRequest(Box::new(error))
    }
}

pub trait LightingBakeJobs {
    /// Start a bake; the job it runs as.
    fn start(
        &mut self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        action: LightingBakeAction,
    ) -> Result<EditorJobId, LightingBakeError>;
    /// Cancel the bake running as job `id`; whether one was.
    fn cancel(&mut self, session: &mut EditorSession, id: EditorJobId) -> bool;
    /// Move the running bake on.
    fn tick(&mut self, session: &mut EditorSession, render: &RenderCoordinator) -> Vec<EditorRefreshHint>;
    /// Read the project's bake profile again, for the lighting guides the
    /// Viewport draws and the lighting status the inspector shows.
    fn scan_profile(&mut self, session: &mut EditorSession, render: &RenderCoordinator) -> Vec<EditorRefreshHint>;
    /// Stop the running bake and wait for its workers.
    fn shutdown(&mut self);
}

pub struct LightingBakeProvider {
    pub package: &'static str,
    pub create: fn() -> Box<dyn LightingBakeJobs>,
}

/// The lighting bakes of the first registered package, if one is.
pub(crate) fn create() -> Option<Box<dyn LightingBakeJobs>> {
    acacia_editor_protocol::editor_registry()
        .entries::<LightingBakeProvider>()
        .iter()
        .min_by_key(|provider| provider.package)
        .map(|provider| (provider.create)())
}
