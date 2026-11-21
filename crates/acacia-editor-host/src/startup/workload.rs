use std::path::Path;

pub(crate) fn write_render_project(root: &Path, packages: &str) {
    std::fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"scene-view\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .unwrap();
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
pub use rendered::{FirstFrame, StartupPhase, reach_first_frame};

#[cfg(feature = "editor-package-acacia-rendering3d")]
mod rendered {
    use super::*;

    use crate::{
        render_coordinator::VisibleRenderers,
        startup::{prepare_editor, renderers},
        viewport_contract::ViewportRenderer,
    };
    use acacia_editor::viewport::ViewportSurfaceKind;

    pub enum StartupPhase {
        Initialized,
        FirstFrame,
    }

    pub struct FirstFrame {
        pub bytes: usize,
        #[cfg(feature = "benchmarks")]
        pub adapter_identity: String,
    }

    pub fn reach_first_frame(
        project: &Path,
        state: &Path,
        mut observed: impl FnMut(StartupPhase),
    ) -> Result<FirstFrame, String> {
        let gpu = crate::viewport_world::shared_test_gpu()
            .ok_or("the editor startup GPU is unavailable")?
            .with_pipeline_waiting(false);
        #[cfg(feature = "benchmarks")]
        let adapter_identity = format!("{:?}", gpu.adapter_info());
        let paths = acacia_paths::AcaciaPaths::from_root(state);
        let prepared = prepare_editor(project, true, None).map_err(|error| error.to_string())?;
        if let Some(failure) = prepared.failure {
            return Err(failure);
        }
        let mut session = prepared.session;
        let mut visible = VisibleRenderers {
            viewport: ViewportRenderer::new_with_gpu(64, 64, gpu.clone()),
            asset_preview: ViewportRenderer::new_with_gpu(1, 1, gpu.clone()),
            game_view: ViewportRenderer::new_with_gpu(1, 1, gpu.clone()),
        };
        let mut thumbnails = ViewportRenderer::new_with_gpu(1, 1, gpu);
        renderers::initialize_renderers(&mut session, &mut visible, &mut thumbnails, Some(&paths));
        observed(StartupPhase::Initialized);
        let pixels = visible.viewport.capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )?;
        assert!(!pixels.is_empty());
        observed(StartupPhase::FirstFrame);
        Ok(FirstFrame {
            bytes: pixels.len(),
            #[cfg(feature = "benchmarks")]
            adapter_identity,
        })
    }
}

#[cfg(feature = "benchmarks")]
pub fn prepare_fixture(destination: &Path) -> Result<(), String> {
    if !destination.is_absolute() || destination.exists() {
        return Err("startup preparation requires a fresh absolute directory".into());
    }
    let project = destination.join("project");
    std::fs::create_dir_all(&project).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(destination.join("state")).map_err(|error| error.to_string())?;
    write_render_project(&project, "\"acacia-rendering3d\"");
    crate::startup::prepare_editor(&project, true, None).map_err(|error| error.to_string())?;
    Ok(())
}
