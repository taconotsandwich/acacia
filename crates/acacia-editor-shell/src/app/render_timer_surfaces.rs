use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;

use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

use super::game_view::{viewport_render_metrics, ViewportSurfaceMetrics};
use super::viewport_preview::{sync_asset_preview, ViewportPreviewKey};
use super::viewport_startup::viewport_needs_startup_render;
use super::{
    request_viewport_frames, VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST,
};

pub(super) struct SurfaceFrame {
    pub(super) bytes: Vec<u8>,
    pub(super) width: u32,
    pub(super) height: u32,
}

pub(super) struct AssetPreviewSurfaceTick {
    pub(super) frame: Option<SurfaceFrame>,
    pub(super) error: Option<String>,
    pub(super) advanced: bool,
}

pub(super) fn drive_asset_preview_surface(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    frame_requests: &Rc<RefCell<u8>>,
    active_key: &Rc<RefCell<Option<ViewportPreviewKey>>>,
    visible: bool,
    surface: Option<ViewportSurfaceMetrics>,
    scale: f32,
    playing: bool,
) -> AssetPreviewSurfaceTick {
    let mut renderer = renderer.borrow_mut();
    let drive_continuously = visible && viewport_needs_startup_render(&renderer.debug_stats());
    let mut size_changed = false;

    let render_size = visible
        .then(|| viewport_render_metrics(surface, scale))
        .flatten();
    if let Some(metrics) = render_size {
        let (width, height) = metrics.size();
        let old_size = (renderer.width(), renderer.height());
        renderer.resize_display(width, height, metrics.scale_factor);
        if (width, height) != old_size {
            size_changed = true;
            request_viewport_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    if visible && renderer.has_pending_readback() && !drive_continuously {
        if let Some(bytes) = renderer.poll_pending_frame() {
            return AssetPreviewSurfaceTick {
                frame: Some(SurfaceFrame {
                    bytes,
                    width: renderer.width(),
                    height: renderer.height(),
                }),
                error: None,
                advanced: true,
            };
        }
    }

    let requested_frames = *frame_requests.borrow();
    let should_render = drive_continuously || (visible && (requested_frames > 0 || size_changed));
    if !should_render {
        return AssetPreviewSurfaceTick {
            frame: None,
            error: None,
            advanced: false,
        };
    }

    let mut error = None;
    if !playing {
        match sync_asset_preview(window, host, &mut renderer, active_key) {
            Ok(changed) => {
                if changed {
                    request_viewport_frames(frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
            }
            Err(err) => {
                error = Some(err);
            }
        }
    }

    if !drive_continuously {
        let mut requests = frame_requests.borrow_mut();
        if *requests > 0 {
            *requests -= 1;
        }
    }

    let bytes = renderer.render();
    AssetPreviewSurfaceTick {
        frame: visible.then(|| SurfaceFrame {
            bytes,
            width: renderer.width(),
            height: renderer.height(),
        }),
        error,
        advanced: true,
    }
}
