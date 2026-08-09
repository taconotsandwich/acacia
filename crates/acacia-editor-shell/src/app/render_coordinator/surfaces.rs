use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_editor::viewport::{
    ViewportOverlayPlane, ViewportPayloadRoute, ViewportPixelFormat, ViewportRowStride,
    ViewportSurfaceKind,
};
use glam::Vec3;
use slint::Image;

use crate::thumbnails::ThumbnailCache;
#[cfg(feature = "editor-package-acacia-render3d")]
use crate::viewport::{
    presentation::poll_pending_presentation,
    rendering::{render_presented, render_runtime_presented},
};
#[cfg(not(feature = "editor-package-acacia-render3d"))]
use crate::viewport_base::{poll_pending_presentation, render_presented, render_runtime_presented};
use crate::viewport_contract::{ViewportPresentation, ViewportRenderer};
use crate::MainWindow;

use super::super::game_view::{
    viewport_render_metrics, RenderBufferMetrics, ViewportSurfaceMetrics,
};
use super::super::viewport_preview::{
    asset_preview_runtime_surface_size, asset_preview_uses_runtime_surface,
    selected_static_image_preview_asset, static_image_preview_key, sync_asset_preview,
    sync_authoring_viewport_preview, ViewportPreviewKey,
};
use super::super::{VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST};
use super::{
    consume_frame_request, editor_surface_should_render, request_frames,
    viewport_needs_startup_render, RenderCoordinator, RenderState,
};
use acacia_editor::session::PlayFrame;

struct AssetPreviewSurfaceTick {
    frame: Option<ViewportPresentation>,
    image: Option<Image>,
    error: Option<String>,
    advanced: bool,
}

struct WorldViewportSurfaceTick {
    frame: Option<ViewportPresentation>,
    view_mode: Option<crate::viewport_contract::ViewportViewMode>,
    play_error: Option<String>,
    preview_error: Option<String>,
    advanced: bool,
}

struct GameViewSurfaceTick {
    frame: Option<ViewportPresentation>,
    camera_status: Option<String>,
    play_error: Option<String>,
    advanced: bool,
}

pub(in crate::app) struct VisibleSurfaceDrive<'a> {
    pub(in crate::app) world: WorldViewportSurfaceDrive<'a>,
    pub(in crate::app) asset_preview: AssetPreviewSurfaceDrive<'a>,
    pub(in crate::app) game_view: GameViewSurfaceDrive<'a>,
}

pub(in crate::app) struct WorldViewportSurfaceDrive<'a> {
    pub(in crate::app) session: &'a Rc<RefCell<EditorSession>>,
    pub(in crate::app) visible: bool,
    pub(in crate::app) surface: Option<ViewportSurfaceMetrics>,
    pub(in crate::app) scale: f32,
    pub(in crate::app) profiler_drives_render: bool,
    pub(in crate::app) camera_flying: bool,
    pub(in crate::app) fly_dir: Vec3,
    pub(in crate::app) dt: f32,
    pub(in crate::app) preview_target: Option<RenderBufferMetrics>,
    pub(in crate::app) live_frame: Option<&'a PlayFrame>,
    pub(in crate::app) live_snapshot_enabled: bool,
    pub(in crate::app) live_frame_available: bool,
    pub(in crate::app) playing: bool,
}

pub(in crate::app) struct AssetPreviewSurfaceDrive<'a> {
    pub(in crate::app) window: &'a MainWindow,
    pub(in crate::app) session: &'a Rc<RefCell<EditorSession>>,
    pub(in crate::app) thumbnails: &'a ThumbnailCache,
    pub(in crate::app) visible: bool,
    pub(in crate::app) surface: Option<ViewportSurfaceMetrics>,
    pub(in crate::app) scale: f32,
    pub(in crate::app) preview_target: Option<RenderBufferMetrics>,
    pub(in crate::app) playing: bool,
}

pub(in crate::app) struct GameViewSurfaceDrive<'a> {
    pub(in crate::app) session: &'a Rc<RefCell<EditorSession>>,
    pub(in crate::app) visible: bool,
    pub(in crate::app) render_surface: Option<RenderBufferMetrics>,
    pub(in crate::app) stepping: bool,
    pub(in crate::app) live_frame: Option<&'a PlayFrame>,
    pub(in crate::app) playing: bool,
}

pub(in crate::app) struct VisibleSurfaceTick {
    pub(in crate::app) world_frame: Option<ViewportPresentation>,
    pub(in crate::app) viewport_view_mode: Option<crate::viewport_contract::ViewportViewMode>,
    pub(in crate::app) asset_preview_frame: Option<ViewportPresentation>,
    pub(in crate::app) asset_preview_image: Option<Image>,
    pub(in crate::app) game_view_frame: Option<ViewportPresentation>,
    pub(in crate::app) play_error: Option<String>,
    pub(in crate::app) viewport_error: Option<String>,
    pub(in crate::app) asset_preview_error: Option<String>,
    pub(in crate::app) game_view_camera_status: Option<String>,
    pub(in crate::app) renderer_advanced: bool,
}

impl RenderCoordinator {
    pub(in crate::app) fn drive_visible_surfaces(
        &self,
        input: VisibleSurfaceDrive<'_>,
    ) -> VisibleSurfaceTick {
        let VisibleSurfaceDrive {
            world: world_input,
            asset_preview: asset_input,
            game_view: game_input,
        } = input;
        let mut state = self.state_mut();
        let RenderState {
            viewport,
            asset_preview,
            game_view,
            viewport_requests,
            asset_preview_requests,
            game_view_requests,
            active_viewport_preview,
            active_asset_preview,
            timeline_scrub,
        } = &mut *state;
        let world = drive_world_viewport_surface(
            world_input,
            viewport,
            viewport_requests,
            active_viewport_preview,
        );
        let asset = drive_asset_preview_surface(
            asset_input,
            asset_preview,
            asset_preview_requests,
            active_asset_preview,
        );
        let game = drive_game_view_surface(
            game_input,
            game_view,
            game_view_requests,
            timeline_scrub.is_active(),
        );
        assert_live_surface_projection(
            world.frame.as_ref(),
            Some(ViewportSurfaceKind::EditorWorld),
        );
        assert_live_surface_projection(asset.frame.as_ref(), None);
        assert_live_surface_projection(
            game.frame.as_ref(),
            Some(ViewportSurfaceKind::RuntimeGameView),
        );
        VisibleSurfaceTick {
            world_frame: world.frame,
            viewport_view_mode: world.view_mode,
            asset_preview_frame: asset.frame,
            asset_preview_image: asset.image,
            game_view_frame: game.frame,
            play_error: game.play_error.or(world.play_error),
            viewport_error: world.preview_error,
            asset_preview_error: asset.error,
            game_view_camera_status: game.camera_status,
            renderer_advanced: world.advanced || asset.advanced || game.advanced,
        }
    }
}

fn assert_live_surface_projection(
    frame: Option<&ViewportPresentation>,
    expected_kind: Option<ViewportSurfaceKind>,
) {
    let Some(frame) = frame else {
        return;
    };
    if let Some(expected_kind) = expected_kind {
        debug_assert_eq!(frame.surface.kind, expected_kind);
    }
    debug_assert_eq!(frame.surface.pixel_format, ViewportPixelFormat::Rgba8);
    debug_assert_eq!(
        frame.surface.row_stride,
        ViewportRowStride::PaddedReadbackDepaddedToTight
    );
    debug_assert_eq!(
        frame.surface.payload_route,
        ViewportPayloadRoute::CpuReadbackFrame
    );
    let expected_overlay = match frame.surface.kind {
        ViewportSurfaceKind::EditorWorld => ViewportOverlayPlane::Separate,
        ViewportSurfaceKind::RuntimeGameView => ViewportOverlayPlane::None,
    };
    debug_assert_eq!(frame.surface.overlay_plane, expected_overlay);
    debug_assert_eq!(frame.surface.width, frame.image.size().width);
    debug_assert_eq!(frame.surface.height, frame.image.size().height);
}

fn drive_world_viewport_surface(
    input: WorldViewportSurfaceDrive<'_>,
    renderer: &mut ViewportRenderer,
    frame_requests: &mut u8,
    active_key: &mut Option<ViewportPreviewKey>,
) -> WorldViewportSurfaceTick {
    let WorldViewportSurfaceDrive {
        session,
        visible,
        surface,
        scale,
        profiler_drives_render,
        camera_flying,
        fly_dir,
        dt,
        preview_target,
        live_frame,
        live_snapshot_enabled,
        live_frame_available,
        playing,
    } = input;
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
        request_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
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
            request_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    let requested_frames = *frame_requests;
    let should_render = editor_surface_should_render(
        drive_continuously,
        visible,
        requested_frames,
        size_changed,
        live_frame_available,
    );
    if !should_render {
        let frame = poll_pending_presentation(renderer).filter(|_| visible);
        return WorldViewportSurfaceTick {
            frame,
            view_mode: None,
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
        match sync_authoring_viewport_preview(session, renderer, active_key) {
            Ok(changed) => {
                if changed {
                    request_frames(frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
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

    consume_frame_request(frame_requests, drive_continuously);

    let frame = render_presented(renderer);
    WorldViewportSurfaceTick {
        frame: frame.filter(|_| visible),
        view_mode: Some(renderer.view_mode()),
        play_error,
        preview_error,
        advanced: true,
    }
}

fn drive_asset_preview_surface(
    input: AssetPreviewSurfaceDrive<'_>,
    renderer: &mut ViewportRenderer,
    frame_requests: &mut u8,
    active_key: &mut Option<ViewportPreviewKey>,
) -> AssetPreviewSurfaceTick {
    let AssetPreviewSurfaceDrive {
        window,
        session,
        thumbnails,
        visible,
        surface,
        scale,
        preview_target,
        playing,
    } = input;
    if visible {
        let snapshot = session.borrow().snapshot();
        if let Some(asset) = selected_static_image_preview_asset(&snapshot) {
            let key = static_image_preview_key(asset);
            if active_key.as_ref() == Some(&key) {
                return AssetPreviewSurfaceTick {
                    frame: None,
                    image: None,
                    error: None,
                    advanced: false,
                };
            }
            let image = thumbnails.image_preview_for(asset, &snapshot.project_path);
            *active_key = Some(key);
            return AssetPreviewSurfaceTick {
                frame: None,
                image,
                error: None,
                advanced: false,
            };
        }
    }

    let drive_continuously = visible && viewport_needs_startup_render(&renderer.debug_stats());
    let mut size_changed = false;
    let desired_render_size =
        |active_key: &Option<ViewportPreviewKey>| -> Option<RenderBufferMetrics> {
            if !visible {
                return None;
            }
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

    let render_size = desired_render_size(active_key);
    if let Some(metrics) = render_size {
        let (width, height) = metrics.size();
        let old_size = (renderer.width(), renderer.height());
        renderer.resize_display(width, height, metrics.scale_factor);
        if (width, height) != old_size {
            size_changed = true;
            request_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    let requested_frames = *frame_requests;
    let should_render = drive_continuously || (visible && (requested_frames > 0 || size_changed));
    if !should_render {
        let frame = poll_pending_presentation(renderer).filter(|_| visible);
        return AssetPreviewSurfaceTick {
            frame,
            image: None,
            error: None,
            advanced: false,
        };
    }

    let mut error = None;
    if !playing {
        match sync_asset_preview(window, session, renderer, active_key) {
            Ok(changed) => {
                if changed {
                    request_frames(frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
            }
            Err(err) => {
                error = Some(err);
            }
        }
    }

    let render_size = desired_render_size(active_key);
    if let Some(metrics) = render_size {
        let (width, height) = metrics.size();
        let old_size = (renderer.width(), renderer.height());
        renderer.resize_display(width, height, metrics.scale_factor);
        if (width, height) != old_size {
            request_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    consume_frame_request(frame_requests, drive_continuously);

    let uses_runtime_surface = active_key
        .as_ref()
        .is_some_and(asset_preview_uses_runtime_surface);
    let frame = if uses_runtime_surface {
        render_runtime_presented(renderer)
    } else {
        render_presented(renderer)
    };
    AssetPreviewSurfaceTick {
        frame: frame.filter(|_| visible),
        image: None,
        error,
        advanced: true,
    }
}

fn drive_game_view_surface(
    input: GameViewSurfaceDrive<'_>,
    renderer: &mut ViewportRenderer,
    frame_requests: &mut u8,
    scrubbing: bool,
) -> GameViewSurfaceTick {
    let GameViewSurfaceDrive {
        session,
        visible,
        render_surface,
        stepping,
        live_frame,
        playing,
    } = input;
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
            request_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    let requested_frames = *frame_requests;
    let should_render = editor_surface_should_render(
        drive_continuously,
        visible,
        requested_frames,
        size_changed,
        live_frame_available,
    );
    if !should_render {
        let frame = poll_pending_presentation(renderer).filter(|_| visible);
        return GameViewSurfaceTick {
            frame,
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
        match session.borrow().to_node_file() {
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

    consume_frame_request(frame_requests, drive_continuously);

    let frame = render_runtime_presented(renderer);
    GameViewSurfaceTick {
        frame: frame.filter(|_| visible),
        camera_status: Some(renderer.runtime_camera_status()),
        play_error,
        advanced: true,
    }
}
