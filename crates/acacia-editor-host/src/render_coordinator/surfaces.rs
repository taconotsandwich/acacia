use acacia_editor::session::EditorSession;
use acacia_editor::state::AuthoredWorld;
use acacia_editor::viewport::ViewportSurfaceKind;
use glam::Vec3;

use crate::viewport_contract::{Presentation, PublishedSurface};
use crate::world_view::WorldView;

use super::gizmos::ExtensionGizmos;
use super::shown_worlds::show_in_game_view;
use super::{
    RenderCoordinator, RenderState, VisibleRenderers, consume_frame_request, editor_surface_should_render,
    request_frames, viewport_needs_startup_render,
};
use super::{VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST};
use crate::game_view_metrics::{RenderBufferMetrics, ViewportSurfaceMetrics, viewport_render_metrics};
use crate::viewport_preview::{
    asset_preview_runtime_surface_size, asset_preview_uses_runtime_surface, selected_static_image_preview_asset,
    static_image_preview_key, sync_asset_preview, sync_authoring_viewport_preview,
};
use crate::viewport_preview_key::ViewportPreviewKey;
use acacia_editor::session::PlayFrame;

struct AssetPreviewSurfaceTick {
    frame: Option<PublishedSurface>,
    image: Option<acacia_editor::state::AssetEntry>,
    error: Option<String>,
    advanced: bool,
}

struct WorldViewportSurfaceTick {
    frame: Option<PublishedSurface>,
    view_mode: Option<crate::viewport_contract::ViewportViewMode>,
    play_error: Option<String>,
    preview_error: Option<String>,
    gizmo_errors: Vec<String>,
    advanced: bool,
}

struct GameViewSurfaceTick {
    frame: Option<PublishedSurface>,
    camera_status: Option<String>,
    play_error: Option<String>,
    advanced: bool,
}

pub struct VisibleSurfaceDrive<'a> {
    pub world: WorldViewportSurfaceDrive<'a>,
    pub asset_preview: AssetPreviewSurfaceDrive<'a>,
    pub game_view: GameViewSurfaceDrive<'a>,
}

pub struct WorldViewportSurfaceDrive<'a> {
    pub session: &'a EditorSession,
    /// The snapshot the gizmo drawers read the authored world from.
    pub published: &'a acacia_editor::state::EditorPanelSnapshot,
    pub visible: bool,
    pub surface: Option<ViewportSurfaceMetrics>,
    pub scale: f32,
    pub profiler_drives_render: bool,
    pub camera_flying: bool,
    pub fly_dir: Vec3,
    pub dt: f32,
    pub preview_target: Option<RenderBufferMetrics>,
    pub live_frame: Option<&'a PlayFrame>,
    pub live_snapshot_enabled: bool,
    pub playing: bool,
}

pub struct AssetPreviewSurfaceDrive<'a> {
    pub selection: &'a acacia_editor::presentation::preview::AssetPreviewSelection,
    pub published: &'a acacia_editor::state::EditorPanelSnapshot,
    pub session: &'a EditorSession,
    pub visible: bool,
    pub surface: Option<ViewportSurfaceMetrics>,
    pub scale: f32,
    pub preview_target: Option<RenderBufferMetrics>,
    pub playing: bool,
}

pub struct GameViewSurfaceDrive<'a> {
    pub session: &'a EditorSession,
    pub visible: bool,
    pub render_surface: Option<RenderBufferMetrics>,
    pub playing: bool,
}

#[derive(Default)]
pub struct VisibleSurfaceTick {
    pub world_frame: Option<PublishedSurface>,
    pub viewport_view_mode: Option<crate::viewport_contract::ViewportViewMode>,
    pub asset_preview_frame: Option<PublishedSurface>,
    pub asset_preview_image: Option<acacia_editor::state::AssetEntry>,
    pub game_view_frame: Option<PublishedSurface>,
    pub play_error: Option<String>,
    pub viewport_error: Option<String>,
    pub asset_preview_error: Option<String>,
    pub game_view_camera_status: Option<String>,
    /// Gizmo drawers that failed this frame for the first time.
    pub gizmo_errors: Vec<String>,
    pub renderer_advanced: bool,
}

impl RenderCoordinator {
    /// Take over from renderers that drew nothing, keeping everything else.
    pub(crate) fn replace_renderers(&self, renderers: super::VisibleRenderers, world_loaded: bool) {
        let mut state = self.state_mut();
        state.views = Some(renderers);
        state.active_viewport_preview = world_loaded.then_some(ViewportPreviewKey::World);
        state.active_asset_preview = None;
        state.shown = super::ShownWorlds::default();
    }

    pub fn drive_visible_surfaces(&self, input: VisibleSurfaceDrive<'_>) -> VisibleSurfaceTick {
        let VisibleSurfaceDrive {
            world: world_input,
            asset_preview: asset_input,
            game_view: game_input,
        } = input;
        let mut state = self.state_mut();
        let RenderState {
            views,
            viewport_requests,
            background_capture_requests,
            asset_preview_requests,
            game_view_requests,
            viewport_measured,
            asset_preview_measured,
            game_view_measured,
            active_viewport_preview,
            active_asset_preview,
            shown,
            timeline_scrub,
            viewport_play_generation,
            extension_gizmos,
            ..
        } = &mut *state;
        let Some(VisibleRenderers {
            viewport,
            asset_preview,
            game_view,
        }) = views.as_mut()
        else {
            state.driven_requests = state.requests();
            return VisibleSurfaceTick::default();
        };
        let world = drive_world_viewport_surface(
            world_input,
            WorldViewportState {
                renderer: &mut **viewport,
                frame_requests: viewport_requests,
                background_frames: background_capture_requests,
                measured: viewport_measured,
                active_key: active_viewport_preview,
                shown: &mut shown.viewport,
                drawn_generation: viewport_play_generation,
                gizmos: extension_gizmos,
            },
        );
        let asset = drive_asset_preview_surface(
            asset_input,
            &mut **asset_preview,
            asset_preview_requests,
            asset_preview_measured,
            active_asset_preview,
        );
        let game = drive_game_view_surface(
            game_input,
            &mut **game_view,
            game_view_requests,
            game_view_measured,
            timeline_scrub.is_active(),
            &mut shown.game_view,
        );
        state.driven_requests = state.requests();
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
            gizmo_errors: world.gizmo_errors,
            renderer_advanced: world.advanced || asset.advanced || game.advanced,
        }
    }
}

/// Render a frame of `kind` into a texture the UI samples. A frame skipped
/// because the UI still holds every texture is asked for again, so the
/// surface does not settle on an older frame.
fn present(
    renderer: &mut dyn WorldView,
    kind: ViewportSurfaceKind,
    frame_requests: &mut u8,
) -> Option<PublishedSurface> {
    match renderer.present(kind) {
        Presentation::Published(surface) => Some(surface),
        Presentation::Busy => {
            request_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
            None
        }
        Presentation::Unavailable => None,
    }
}

/// A surface that renders nothing new keeps showing the frame it published
/// last. A hidden one frees its other textures.
fn keep_presentation(renderer: &mut dyn WorldView, visible: bool) -> Option<PublishedSurface> {
    if !visible {
        renderer.trim_presentation();
    }
    None
}

/// The size the frontend measured for a visible surface, noting in `measured`
/// once it has reported one. The editor 2D camera frames a world from the
/// size of its first render, so a surface draws no world until `measured`.
fn measured_render_metrics(
    measured: &mut bool,
    visible: bool,
    surface: Option<ViewportSurfaceMetrics>,
    scale: f32,
) -> Option<RenderBufferMetrics> {
    let metrics = visible.then(|| viewport_render_metrics(surface, scale)).flatten();
    *measured |= metrics.is_some();
    metrics
}

/// The render state the Viewport's drive reads and updates.
struct WorldViewportState<'a> {
    renderer: &'a mut dyn WorldView,
    frame_requests: &'a mut u8,
    background_frames: &'a mut u8,
    measured: &'a mut bool,
    active_key: &'a mut Option<ViewportPreviewKey>,
    /// The authored world the renderer shows.
    shown: &'a mut Option<AuthoredWorld>,
    drawn_generation: &'a mut Option<u64>,
    gizmos: &'a mut Option<ExtensionGizmos>,
}

fn drive_world_viewport_surface(
    input: WorldViewportSurfaceDrive<'_>,
    state: WorldViewportState<'_>,
) -> WorldViewportSurfaceTick {
    let WorldViewportState {
        renderer,
        frame_requests,
        background_frames,
        measured,
        active_key,
        shown,
        drawn_generation,
        gizmos,
    } = state;
    let WorldViewportSurfaceDrive {
        session,
        published,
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
        playing,
    } = input;
    let content_pending =
        visible && (viewport_needs_startup_render(&renderer.startup_stats()) || renderer.pipelines_need_frame());
    let drive_continuously = profiler_drives_render || camera_flying || content_pending;
    let live_frame = live_frame.filter(|frame| live_snapshot_enabled && Some(frame.generation) != *drawn_generation);
    let live_frame_available = live_frame.is_some();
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

    let render_size = measured_render_metrics(measured, visible, surface, scale);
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
    let should_render = *background_frames > 0
        || (*measured
            && editor_surface_should_render(
                drive_continuously || (visible && renderer.needs_more_frames()),
                visible,
                requested_frames,
                size_changed,
                live_frame_available,
            ));
    if !should_render {
        let frame = keep_presentation(renderer, visible);
        return WorldViewportSurfaceTick {
            frame,
            view_mode: None,
            play_error: None,
            preview_error: None,
            gizmo_errors: Vec::new(),
            advanced: false,
        };
    }

    let mut play_error = None;
    let mut preview_error = None;
    if let Some(frame) = live_frame {
        *drawn_generation = Some(frame.generation);
        *shown = None;
        if let Err(err) = renderer.apply_runtime_snapshot(&frame.live, &frame.ui_canvases) {
            play_error = Some(format!("play world snapshot apply failed: {err}"));
        }
    } else if !playing {
        match sync_authoring_viewport_preview(session, renderer, active_key) {
            Ok(changed) => {
                if changed {
                    *shown = None;
                    request_frames(frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
            }
            Err(err) => {
                preview_error = Some(err.to_string());
            }
        }
    }

    // Gizmo drawers draw the authored world, so Play draws none.
    let mut gizmo_errors = Vec::new();
    if let Some(gizmos) = gizmos.as_mut() {
        if playing {
            renderer.set_extension_gizmos(Vec::new());
        } else {
            let drawn = gizmos.draw(published);
            renderer.set_extension_gizmos(drawn.shapes);
            gizmo_errors = drawn.errors;
        }
    }

    if camera_flying {
        renderer.fly_view(fly_dir, dt);
    }

    consume_frame_request(frame_requests, drive_continuously);
    *background_frames = background_frames.saturating_sub(1);

    let frame = present(renderer, ViewportSurfaceKind::EditorWorld, frame_requests);
    WorldViewportSurfaceTick {
        frame: frame.filter(|_| visible),
        view_mode: Some(renderer.view_mode()),
        play_error,
        preview_error,
        gizmo_errors,
        advanced: true,
    }
}

fn drive_asset_preview_surface(
    input: AssetPreviewSurfaceDrive<'_>,
    renderer: &mut dyn WorldView,
    frame_requests: &mut u8,
    measured: &mut bool,
    active_key: &mut Option<ViewportPreviewKey>,
) -> AssetPreviewSurfaceTick {
    let AssetPreviewSurfaceDrive {
        selection,
        published,
        session,
        visible,
        surface,
        scale,
        preview_target,
        playing,
    } = input;
    if visible && let Some(asset) = selected_static_image_preview_asset(published) {
        let key = static_image_preview_key(asset);
        if active_key.as_ref() == Some(&key) {
            return AssetPreviewSurfaceTick {
                frame: None,
                image: None,
                error: None,
                advanced: false,
            };
        }
        let image = Some(asset.clone());
        *active_key = Some(key);
        return AssetPreviewSurfaceTick {
            frame: None,
            image,
            error: None,
            advanced: false,
        };
    }

    let drive_continuously =
        visible && (viewport_needs_startup_render(&renderer.startup_stats()) || renderer.pipelines_need_frame());
    let mut size_changed = false;
    let measured_size = measured_render_metrics(measured, visible, surface, scale);
    let desired_render_size = |active_key: &Option<ViewportPreviewKey>| -> Option<RenderBufferMetrics> {
        if !visible {
            return None;
        }
        if let Some(key) = active_key.as_ref()
            && asset_preview_uses_runtime_surface(key)
        {
            return preview_target.or_else(|| {
                asset_preview_runtime_surface_size(key)
                    .map(|[width, height]| RenderBufferMetrics::new(width, height, 1.0))
            });
        }
        measured_size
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
    let should_render =
        drive_continuously || (visible && (requested_frames > 0 || size_changed || renderer.needs_more_frames()));
    if !should_render {
        let frame = keep_presentation(renderer, visible);
        return AssetPreviewSurfaceTick {
            frame,
            image: None,
            error: None,
            advanced: false,
        };
    }

    let mut error = None;
    if !playing {
        match sync_asset_preview(selection, session, renderer, active_key) {
            Ok(changed) => {
                if changed {
                    request_frames(frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
            }
            Err(err) => {
                error = Some(err.to_string());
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

    let uses_runtime_surface = active_key.as_ref().is_some_and(asset_preview_uses_runtime_surface);
    // A UIDocument preview renders at its own size. Any other preview draws
    // a world, so it waits, keeping its frame requests, for the panel's size.
    if !uses_runtime_surface && !*measured {
        let frame = keep_presentation(renderer, visible);
        return AssetPreviewSurfaceTick {
            frame,
            image: None,
            error,
            advanced: false,
        };
    }

    consume_frame_request(frame_requests, drive_continuously);

    let frame = if uses_runtime_surface {
        present(renderer, ViewportSurfaceKind::RuntimeGameView, frame_requests)
    } else {
        present(renderer, ViewportSurfaceKind::EditorWorld, frame_requests)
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
    renderer: &mut dyn WorldView,
    frame_requests: &mut u8,
    measured: &mut bool,
    scrubbing: bool,
    shown: &mut Option<AuthoredWorld>,
) -> GameViewSurfaceTick {
    let GameViewSurfaceDrive {
        session,
        visible,
        render_surface,
        playing,
    } = input;

    // Play is shown as the session drew it, and the editor's own copy of the
    // game neither runs, draws nor follows the running world. A hidden view
    // leaves the newest frame in the ring for when it is shown again, and a
    // session that presents no frames leaves the view without one.
    if playing {
        let frame = match session.play_frames().filter(|_| visible) {
            Some(ring) => match renderer.present_ring_frame(ring) {
                Presentation::Published(surface) => Some(surface),
                Presentation::Busy | Presentation::Unavailable => None,
            },
            None => keep_presentation(renderer, visible),
        };
        return GameViewSurfaceTick {
            advanced: frame.is_some(),
            frame,
            camera_status: session.play_camera_status().map(str::to_owned),
            play_error: None,
        };
    }

    let drive_continuously =
        visible && (viewport_needs_startup_render(&renderer.startup_stats()) || renderer.pipelines_need_frame());
    let mut size_changed = false;
    if let Some(metrics) = render_surface.filter(|_| visible) {
        *measured = true;
        let (width, height) = metrics.size();
        let old_size = (renderer.width(), renderer.height());
        renderer.resize_display(width, height, metrics.scale_factor);
        if (width, height) != old_size {
            size_changed = true;
            request_frames(frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    let requested_frames = *frame_requests;
    let should_render =
        *measured && editor_surface_should_render(drive_continuously, visible, requested_frames, size_changed, false);
    if !should_render {
        let frame = keep_presentation(renderer, visible);
        return GameViewSurfaceTick {
            frame,
            camera_status: None,
            play_error: None,
            advanced: false,
        };
    }

    let mut play_error = None;
    if !scrubbing && let Err(error) = show_in_game_view(session, renderer, shown) {
        play_error = Some(format!("game view {error}"));
    }

    consume_frame_request(frame_requests, drive_continuously);

    let frame = present(renderer, ViewportSurfaceKind::RuntimeGameView, frame_requests);
    GameViewSurfaceTick {
        frame: frame.filter(|_| visible),
        camera_status: Some(renderer.runtime_camera_status()),
        play_error,
        advanced: true,
    }
}
