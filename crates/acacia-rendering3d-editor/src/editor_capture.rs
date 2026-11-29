//! The editor viewport a project test captures, drawing the 3D world the
//! test's session authors.

use std::{cell::RefCell, rc::Rc, time::Duration};

use acacia_editor::{session::EditorSession, viewport::ViewportSurfaceKind};
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_test::{FailureKind, TestFailure};

use acacia_editor_runtime::editor_capture::{EditorCapture, EditorCaptureOpener};

const RENDER3D: EditorCaptureOpener = EditorCaptureOpener {
    package: "acacia-rendering3d",
    order: 10,
    open,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(RENDER3D);
}

fn open(
    session: Rc<RefCell<EditorSession>>,
    width: u32,
    height: u32,
    adapter: Option<acacia_test::TestGpuAdapter>,
) -> Result<Box<dyn EditorCapture>, TestFailure> {
    Ok(Box::new(EditorViewport::new(
        session, width, height, adapter,
    )?))
}

struct EditorViewport {
    renderer: ViewportRenderer,
    session: Rc<RefCell<EditorSession>>,
}

impl EditorViewport {
    fn new(
        session: Rc<RefCell<EditorSession>>,
        width: u32,
        height: u32,
        adapter: Option<acacia_test::TestGpuAdapter>,
    ) -> Result<Self, TestFailure> {
        let root = std::path::PathBuf::from(session.borrow().project_path());
        let config = acacia_rendering_editor::graphics::graphics_config(
            &root,
            acacia_editor_runtime::test_support::play_adapter(adapter),
        )
        .map_err(infrastructure)?;
        // Accumulate complete frames from the first snapshot, before pipelines
        // are warm, just as the shared GPU test helpers do.
        let gpu = acacia_rendering_editor::gpu::create_offscreen_gpu(&config)
            .map_err(|error| TestFailure::new(FailureKind::Capability, error.to_string()))?
            .with_pipeline_waiting(true);
        let mut renderer = ViewportRenderer::new_with_gpu(width, height, gpu);
        renderer
            .set_project_import_store(root.clone(), acacia_asset::ImportTarget::default())
            .map_err(infrastructure)?;
        renderer.set_project_root(root);
        Ok(Self { renderer, session })
    }
}

impl EditorCapture for EditorViewport {
    fn capture(&mut self) -> Result<image::RgbaImage, TestFailure> {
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
