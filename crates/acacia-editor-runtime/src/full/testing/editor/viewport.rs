use std::{cell::RefCell, rc::Rc, time::Duration};

use acacia_editor::{session::EditorSession, viewport::ViewportSurfaceKind};
use acacia_editor_host::viewport::ViewportRenderer;
use acacia_test::{FailureKind, TestFailure};

pub(in crate::full) struct EditorViewport {
    renderer: ViewportRenderer,
    session: Rc<RefCell<EditorSession>>,
}

impl EditorViewport {
    pub(super) fn new(
        session: Rc<RefCell<EditorSession>>,
        width: u32,
        height: u32,
        adapter: Option<acacia_test::TestGpuAdapter>,
    ) -> Result<Self, TestFailure> {
        let root = std::path::PathBuf::from(session.borrow().project_path());
        let mut config =
            crate::full::project_config::graphics_config(&root).map_err(infrastructure)?;
        if let Some(adapter) = adapter {
            config.adapter.software = match adapter {
                acacia_test::TestGpuAdapter::Hardware => acacia_gpu::SoftwareAdapterPolicy::Forbid,
                acacia_test::TestGpuAdapter::Software => acacia_gpu::SoftwareAdapterPolicy::Require,
            };
        }
        // Accumulate complete frames from the first snapshot, before pipelines
        // are warm, just as the shared GPU test helpers do.
        let gpu = crate::full::app_stack::create_offscreen_gpu(&config)
            .map_err(|error| TestFailure::new(FailureKind::Capability, error.to_string()))?
            .with_pipeline_waiting(true);
        let mut renderer = ViewportRenderer::new_with_gpu(width, height, gpu);
        renderer
            .set_project_import_store(root.clone(), acacia_asset::ImportTarget::default())
            .map_err(infrastructure)?;
        renderer.set_project_root(root);
        Ok(Self { renderer, session })
    }

    pub(in crate::full) fn capture(&mut self) -> Result<image::RgbaImage, TestFailure> {
        let session = self.session.try_borrow().map_err(infrastructure)?;
        let world = session.to_node_file().map_err(infrastructure)?;
        let selected = session.snapshot().selected_node_id;
        drop(session);
        self.renderer.reload_world(&world).map_err(infrastructure)?;
        self.renderer
            .set_selection((!selected.is_empty()).then_some(selected));
        self.renderer.cut_editor_camera();
        let bytes = self
            .renderer
            .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(2))
            .map_err(infrastructure)?;
        image::RgbaImage::from_raw(self.renderer.width(), self.renderer.height(), bytes)
            .ok_or_else(|| infrastructure("Editor viewport returned invalid RGBA dimensions"))
    }
}

fn infrastructure(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error.to_string())
}
