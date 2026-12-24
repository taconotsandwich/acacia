use std::path::Path;

use crate::viewport::ViewportRenderer;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::startup::{prepare_editor, renderers};

pub enum StartupPhase {
    Initialized,
    FirstFrame,
}

pub struct FirstFrame {
    pub bytes: usize,
    #[cfg(feature = "benchmarks")]
    pub adapter_identity: String,
}

/// Failure reaching the editor's first rendered frame.
#[derive(Debug, thiserror::Error)]
pub enum StartupWorkloadError {
    #[error("the editor startup GPU is unavailable")]
    GpuUnavailable,
    #[error("{0}")]
    PrepareEditor(#[source] Box<acacia_editor_host::startup::EditorStartupError>),
    #[error("{0}")]
    Capture(#[source] Box<acacia_editor_host::world_view::WorldViewError>),
}

pub fn reach_first_frame(
    project: &Path,
    state: &Path,
    mut observed: impl FnMut(StartupPhase),
) -> Result<FirstFrame, StartupWorkloadError> {
    let gpu = crate::viewport_world::shared_test_gpu()
        .ok_or(StartupWorkloadError::GpuUnavailable)?
        .with_pipeline_waiting(false);
    #[cfg(feature = "benchmarks")]
    let adapter_identity = acacia_gpu::test_helpers::GpuFacts::from_device(&gpu).evidence_line();
    let paths = acacia_paths::AcaciaPaths::from_root(state);
    let prepared = prepare_editor(project, true, None, &|_| {})
        .map_err(|error| StartupWorkloadError::PrepareEditor(Box::new(error)))?;
    if let Some(failure) = prepared.failure {
        return Err(StartupWorkloadError::PrepareEditor(Box::new(failure)));
    }
    let mut session = prepared.session;
    let mut visible = crate::startup::Renderers {
        viewport: ViewportRenderer::new_with_gpu(64, 64, gpu.clone()),
        asset_preview: ViewportRenderer::new_with_gpu(1, 1, gpu.clone()),
        game_view: ViewportRenderer::new_with_gpu(1, 1, gpu.clone()),
        thumbnails: ViewportRenderer::new_with_gpu(1, 1, gpu),
    }
    .into_world_views();
    renderers::initialize_renderers(&mut session, &mut visible, Some(&paths));
    observed(StartupPhase::Initialized);
    let pixels = visible
        .viewport
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .map_err(|error| StartupWorkloadError::Capture(Box::new(error)))?;
    assert!(!pixels.is_empty());
    observed(StartupPhase::FirstFrame);
    Ok(FirstFrame {
        bytes: pixels.len(),
        #[cfg(feature = "benchmarks")]
        adapter_identity,
    })
}
