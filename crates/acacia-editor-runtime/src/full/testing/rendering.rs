use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_test::{FailureKind, TestFailure};

pub(super) fn install(
    app: &mut App,
    project: &Path,
    width: u32,
    height: u32,
) -> Result<(), PlayError> {
    #[cfg(not(feature = "editor-package-acacia-rendering"))]
    {
        let _ = (app, project, width, height);
        Err(PlayError::backend("offscreen rendering is unavailable"))
    }
    #[cfg(feature = "editor-package-acacia-rendering")]
    {
        super::super::imported_assets::hydrate_render_assets_from_project(&mut app.world, project)
            .map_err(|error| {
                PlayError::backend(format!("hydrate live test render assets: {error}"))
            })?;
        acacia_test_host::rendering::install(&mut app.world, width, height)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        Ok(())
    }
}

pub(super) async fn capture(
    backend: &super::RuntimePlayBackend,
) -> Result<image::RgbaImage, TestFailure> {
    let capability = |message| TestFailure::new(FailureKind::Capability, message);
    #[cfg(not(feature = "editor-package-acacia-rendering"))]
    {
        let _ = backend;
        Err(capability("this worker has no rendering package"))
    }
    #[cfg(feature = "editor-package-acacia-rendering")]
    {
        if !backend.test_offscreen {
            return Err(capability("frame capture requires offscreen presentation"));
        }
        let play = backend
            .session
            .as_ref()
            .ok_or_else(|| capability("the test runtime has stopped"))?;
        acacia_test_host::rendering::capture(&play.app.world, play.frame).await
    }
}
