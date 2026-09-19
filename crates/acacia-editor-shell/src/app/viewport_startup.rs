use super::{floating_windows::FloatingWindows, gpu_context::EditorGpuContext};
use crate::{viewport_contract::ViewportRenderer, MainWindow};
use acacia_editor::session::EditorSession;
use acacia_editor_host::model_thumbnails::THUMBNAIL_RENDER_SIZE;
use acacia_editor_host::render_coordinator::VisibleRenderers;
use std::{cell::RefCell, rc::Rc};

pub(super) fn create_startup_renderers(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    gpu_context: Option<&EditorGpuContext>,
) -> (VisibleRenderers, ViewportRenderer) {
    let mut visible = VisibleRenderers {
        viewport: create_viewport_renderer(
            super::VIEWPORT_WIDTH,
            super::VIEWPORT_HEIGHT,
            gpu_context,
        ),
        asset_preview: create_viewport_renderer(
            super::VIEWPORT_WIDTH,
            super::VIEWPORT_HEIGHT,
            gpu_context,
        ),
        game_view: create_viewport_renderer(
            super::VIEWPORT_WIDTH,
            super::VIEWPORT_HEIGHT,
            gpu_context,
        ),
    };
    let mut thumbnails =
        create_viewport_renderer(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE, gpu_context);
    acacia_editor_host::startup::renderers::initialize_renderers(
        &mut session.borrow_mut(),
        &mut visible,
        &mut thumbnails,
    );
    super::viewport_surfaces::sync_active_tool_surfaces(
        window,
        floating_windows,
        acacia_editor_host::viewport_input::active_tool_index(
            &session.borrow().snapshot().active_tool,
        ),
    );
    super::viewport_surfaces::sync_viewport_view_mode(
        window,
        floating_windows,
        visible.viewport.view_mode(),
    );
    (visible, thumbnails)
}

fn create_viewport_renderer(
    width: u32,
    height: u32,
    gpu_context: Option<&EditorGpuContext>,
) -> ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    if let Some(gpu_context) = gpu_context {
        return ViewportRenderer::new_with_gpu(width, height, gpu_context.gpu().clone());
    }
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let _ = gpu_context;
    ViewportRenderer::new(width, height)
}
