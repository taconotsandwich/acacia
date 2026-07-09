use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use glam::Vec3;
use slint::Image;

use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

use super::game_view::{viewport_render_metrics, RenderBufferMetrics, ViewportSurfaceMetrics};
use super::play_runtime::LivePlayFrame;
use super::viewport_preview::{
    asset_preview_runtime_surface_size, asset_preview_uses_runtime_surface,
    selected_static_image_preview_asset, static_image_preview_key, sync_asset_preview,
    sync_authoring_viewport_preview, ViewportPreviewKey,
};
use super::viewport_startup::viewport_needs_startup_render;
use super::viewport_surfaces::sync_viewport_view_mode;
use super::{
    editor_surface_can_poll_pending_readback, editor_surface_should_render,
    request_viewport_frames, THUMBS, VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST,
};

pub(super) struct SurfaceFrame {
    pub(super) bytes: Vec<u8>,
    pub(super) width: u32,
    pub(super) height: u32,
}

pub(super) struct AssetPreviewSurfaceTick {
    pub(super) frame: Option<SurfaceFrame>,
    pub(super) image: Option<Image>,
    pub(super) error: Option<String>,
    pub(super) advanced: bool,
}

pub(super) struct WorldViewportSurfaceTick {
    pub(super) frame: Option<SurfaceFrame>,
    pub(super) play_error: Option<String>,
    pub(super) preview_error: Option<String>,
    pub(super) advanced: bool,
}

pub(super) struct GameViewSurfaceTick {
    pub(super) frame: Option<SurfaceFrame>,
    pub(super) camera_status: Option<String>,
    pub(super) play_error: Option<String>,
    pub(super) advanced: bool,
}

pub(super) fn drive_world_viewport_surface(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    frame_requests: &Rc<RefCell<u8>>,
    active_key: &Rc<RefCell<Option<ViewportPreviewKey>>>,
    visible: bool,
    surface: Option<ViewportSurfaceMetrics>,
    scale: f32,
    profiler_drives_render: bool,
    camera_flying: bool,
    fly_dir: Vec3,
    dt: f32,
    preview_target: Option<RenderBufferMetrics>,
    live_frame: Option<&LivePlayFrame>,
    live_snapshot_enabled: bool,
    live_frame_available: bool,
    playing: bool,
) -> WorldViewportSurfaceTick {
    let mut renderer = renderer.borrow_mut();
    let content_pending = visible && viewport_needs_startup_render(&renderer.debug_stats());
    let drive_continuously = profiler_drives_render || camera_flying || content_pending;
    let mut size_changed = false;

    let preview_target_changed = if let Some(metrics) = preview_target {
        let (target_width, target_height) = metrics.size();
        renderer.set_screen_camera_preview_target(target_width, target_height, metrics.scale_factor)
    } else {
        renderer.clear_screen_camera_preview_target()
    };
    if preview_target_changed {
        request_viewport_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
    }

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

    if visible
        && renderer.has_pending_readback()
        && editor_surface_can_poll_pending_readback(drive_continuously, live_frame_available)
    {
        if let Some(bytes) = renderer.poll_pending_frame() {
            return WorldViewportSurfaceTick {
                frame: Some(SurfaceFrame {
                    bytes,
                    width: renderer.width(),
                    height: renderer.height(),
                }),
                play_error: None,
                preview_error: None,
                advanced: true,
            };
        }
    }

    let requested_frames = *frame_requests.borrow();
    let should_render = editor_surface_should_render(
        drive_continuously,
        visible,
        requested_frames,
        size_changed,
        live_frame_available,
    );
    if !should_render {
        return WorldViewportSurfaceTick {
            frame: None,
            play_error: None,
            preview_error: None,
            advanced: false,
        };
    }

    let mut play_error = None;
    let mut preview_error = None;
    if let Some(frame) = live_frame.filter(|_| live_snapshot_enabled) {
        if let Err(err) = renderer.apply_runtime_snapshot(&frame.live, &frame.ui_canvases) {
            play_error = Some(format!("play world snapshot apply failed: {err}"));
        }
    } else if !playing {
        match sync_authoring_viewport_preview(host, &mut renderer, active_key) {
            Ok(changed) => {
                if changed {
                    request_viewport_frames(frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
            }
            Err(err) => {
                preview_error = Some(err);
            }
        }
    }

    if camera_flying {
        renderer.fly_view(fly_dir, dt);
    }

    if !drive_continuously {
        let mut requests = frame_requests.borrow_mut();
        if *requests > 0 {
            *requests -= 1;
        }
    }

    let bytes = renderer.render();
    sync_viewport_view_mode(window, renderer.view_mode());
    WorldViewportSurfaceTick {
        frame: visible.then(|| SurfaceFrame {
            bytes,
            width: renderer.width(),
            height: renderer.height(),
        }),
        play_error,
        preview_error,
        advanced: true,
    }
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
    preview_target: Option<RenderBufferMetrics>,
    playing: bool,
) -> AssetPreviewSurfaceTick {
    if visible {
        let snapshot = host.borrow().service().snapshot();
        if let Some(asset) = selected_static_image_preview_asset(&snapshot) {
            let key = static_image_preview_key(asset);
            if active_key.borrow().as_ref() == Some(&key) {
                return AssetPreviewSurfaceTick {
                    frame: None,
                    image: None,
                    error: None,
                    advanced: false,
                };
            }
            let image =
                THUMBS.with(|thumbs| thumbs.image_preview_for(asset, &snapshot.project_path));
            *active_key.borrow_mut() = Some(key);
            return AssetPreviewSurfaceTick {
                frame: None,
                image,
                error: None,
                advanced: false,
            };
        }
    }

    let mut renderer = renderer.borrow_mut();
    let drive_continuously = visible && viewport_needs_startup_render(&renderer.debug_stats());
    let mut size_changed = false;
    let desired_render_size = || -> Option<RenderBufferMetrics> {
        if !visible {
            return None;
        }
        let active_key = active_key.borrow();
        if let Some(key) = active_key.as_ref() {
            if asset_preview_uses_runtime_surface(key) {
                return preview_target.or_else(|| {
                    asset_preview_runtime_surface_size(key)
                        .map(|[width, height]| RenderBufferMetrics::new(width, height, 1.0))
                });
            }
        }
        viewport_render_metrics(surface, scale)
    };

    let render_size = desired_render_size();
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
                image: None,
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
            image: None,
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

    let render_size = desired_render_size();
    if let Some(metrics) = render_size {
        let (width, height) = metrics.size();
        let old_size = (renderer.width(), renderer.height());
        renderer.resize_display(width, height, metrics.scale_factor);
        if (width, height) != old_size {
            request_viewport_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    if !drive_continuously {
        let mut requests = frame_requests.borrow_mut();
        if *requests > 0 {
            *requests -= 1;
        }
    }

    let uses_runtime_surface = active_key
        .borrow()
        .as_ref()
        .is_some_and(asset_preview_uses_runtime_surface);
    let bytes = if uses_runtime_surface {
        renderer.render_runtime()
    } else {
        renderer.render()
    };
    AssetPreviewSurfaceTick {
        frame: visible.then(|| SurfaceFrame {
            bytes,
            width: renderer.width(),
            height: renderer.height(),
        }),
        image: None,
        error,
        advanced: true,
    }
}

pub(super) fn drive_game_view_surface(
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    frame_requests: &Rc<RefCell<u8>>,
    visible: bool,
    render_surface: Option<RenderBufferMetrics>,
    stepping: bool,
    live_frame: Option<&LivePlayFrame>,
    playing: bool,
    scrubbing: bool,
) -> GameViewSurfaceTick {
    let mut renderer = renderer.borrow_mut();
    let content_pending = visible && viewport_needs_startup_render(&renderer.debug_stats());
    let drive_continuously = (stepping && visible) || content_pending;
    let live_frame_available = live_frame.is_some();
    let mut size_changed = false;

    if let Some(metrics) = render_surface.filter(|_| visible) {
        let (width, height) = metrics.size();
        let old_size = (renderer.width(), renderer.height());
        renderer.resize_display(width, height, metrics.scale_factor);
        if (width, height) != old_size {
            size_changed = true;
            request_viewport_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    if visible
        && renderer.has_pending_readback()
        && editor_surface_can_poll_pending_readback(drive_continuously, live_frame_available)
    {
        if let Some(bytes) = renderer.poll_pending_frame() {
            return GameViewSurfaceTick {
                frame: Some(SurfaceFrame {
                    bytes,
                    width: renderer.width(),
                    height: renderer.height(),
                }),
                camera_status: Some(renderer.runtime_camera_status()),
                play_error: None,
                advanced: true,
            };
        }
    }

    let requested_frames = *frame_requests.borrow();
    let should_render = editor_surface_should_render(
        drive_continuously,
        visible,
        requested_frames,
        size_changed,
        live_frame_available,
    );
    if !should_render {
        return GameViewSurfaceTick {
            frame: None,
            camera_status: None,
            play_error: None,
            advanced: false,
        };
    }

    let mut play_error = None;
    if let Some(frame) = live_frame {
        if let Err(err) = renderer.apply_runtime_snapshot(&frame.live, &frame.ui_canvases) {
            play_error = Some(format!("game view snapshot apply failed: {err}"));
        }
    } else if !playing && !scrubbing {
        match host.borrow().service().to_node_file() {
            Ok(world) => {
                if let Err(err) = renderer.reload_runtime_world(&world) {
                    play_error = Some(format!("game view reload failed: {err}"));
                }
            }
            Err(err) => {
                play_error = Some(format!("game view serialize failed: {err}"));
            }
        }
    }

    if !drive_continuously {
        let mut requests = frame_requests.borrow_mut();
        if *requests > 0 {
            *requests -= 1;
        }
    }

    let bytes = renderer.render_runtime();
    GameViewSurfaceTick {
        frame: visible.then(|| SurfaceFrame {
            bytes,
            width: renderer.width(),
            height: renderer.height(),
        }),
        camera_status: Some(renderer.runtime_camera_status()),
        play_error,
        advanced: true,
    }
}
