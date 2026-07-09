use std::time::Duration;

use acacia_editor::play::PlayModeBackend;
use base64::Engine as _;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::game_view::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use super::live_response::{encode_png, live_error_json, live_success_json};
use super::live_route::LiveSurface;
use super::play_session::{set_play_session_state, PlaySessionState};
use super::viewport_surfaces::game_view_size_from_surfaces;
use super::{summarize, LiveHandles};

/// Render a live editor view surface and return it as a base64 PNG. An explicit
/// width/height resizes that offscreen target for this capture; the next
/// render-timer tick restores the on-screen panel size.
pub(super) fn live_render_frame(
    window: &MainWindow,
    handles: &LiveHandles,
    surface: LiveSurface,
    width: Option<u32>,
    height: Option<u32>,
) -> String {
    let captured = match surface {
        LiveSurface::Viewport => live_render_viewport_frame(window, handles, width, height),
        LiveSurface::GameView => live_render_game_view_frame(window, handles, width, height),
    };
    let (bytes, width, height) = match captured {
        Ok(captured) => captured,
        Err(err) => return live_error_json(&err),
    };
    match encode_png(&bytes, width, height) {
        Ok(png) => {
            let (non_blank, mean_luma) = summarize(&bytes);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
            live_success_json(serde_json::json!({
                "width": width,
                "height": height,
                "nonBlank": non_blank,
                "meanLuma": mean_luma,
                "pngBase64": encoded,
            }))
        }
        Err(err) => live_error_json(&format!("render_frame encode failed: {err}")),
    }
}

fn live_render_viewport_frame(
    window: &MainWindow,
    handles: &LiveHandles,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<(Vec<u8>, u32, u32), String> {
    let mut renderer = handles.renderer.borrow_mut();
    let original_size = (renderer.width(), renderer.height());
    let original_scale = renderer.scale_factor();
    let resized_for_capture = width.is_some() && height.is_some();
    if let (Some(width), Some(height)) = (width, height) {
        renderer.resize(width.clamp(1, 4096), height.clamp(1, 4096));
    }
    let scale = window.window().scale_factor();
    let (game_width_logical, game_height_logical) = game_view_size_from_surfaces(window);
    let game_surface =
        ViewportSurfaceMetrics::from_logical(game_width_logical, game_height_logical, scale);
    let fallback_surface = Some(ViewportSurfaceMetrics {
        device_width: renderer.width(),
        device_height: renderer.height(),
    });
    let bridge = window.global::<EditorBridge>();
    if let Some(metrics) = game_view_render_metrics_with_fallback(
        game_surface,
        fallback_surface,
        bridge.get_game_view_profile_index(),
        scale,
    ) {
        let (target_width, target_height) = metrics.size();
        renderer.set_screen_camera_preview_target(
            target_width,
            target_height,
            metrics.scale_factor,
        );
    } else {
        renderer.clear_screen_camera_preview_target();
    }
    let mut bytes = renderer.render();
    if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
        bytes = frame;
    }
    let captured_size = (renderer.width(), renderer.height());
    if resized_for_capture {
        renderer.resize_display(original_size.0, original_size.1, original_scale);
    }
    Ok((bytes, captured_size.0, captured_size.1))
}

fn live_render_game_view_frame(
    window: &MainWindow,
    handles: &LiveHandles,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<(Vec<u8>, u32, u32), String> {
    let mut renderer = handles.play_renderer.borrow_mut();
    let original_size = (renderer.width(), renderer.height());
    let original_scale = renderer.scale_factor();
    let resized_for_capture = width.is_some() && height.is_some();
    if let (Some(width), Some(height)) = (width, height) {
        renderer.resize(width.clamp(1, 4096), height.clamp(1, 4096));
    }
    if *handles.playing.borrow() {
        let maybe_live = {
            let mut backend = handles.play_backend.borrow_mut();
            if backend.is_active() {
                backend
                    .set_viewport_size(renderer.width(), renderer.height())
                    .map_err(|err| format!("game view resize failed: {err}"))?;
                let live = backend
                    .snapshot()
                    .map_err(|err| format!("game view snapshot failed: {err}"))?;
                let ui_canvases = backend
                    .ui_canvas_snapshots()
                    .map_err(|err| format!("game view UI snapshot failed: {err}"))?;
                Some((live, ui_canvases))
            } else {
                None
            }
        };
        if let Some((live, ui_canvases)) = maybe_live {
            renderer
                .apply_runtime_snapshot(&live, &ui_canvases)
                .map_err(|err| format!("game view snapshot apply failed: {err}"))?;
        } else {
            set_play_session_state(
                window,
                &handles.play_state,
                &handles.playing,
                &handles.paused,
                PlaySessionState::Stopped,
            );
        }
    } else {
        let world = handles
            .host
            .borrow()
            .service()
            .to_node_file()
            .map_err(|err| format!("game view serialize failed: {err}"))?;
        renderer
            .reload_runtime_world(&world)
            .map_err(|err| format!("game view reload failed: {err}"))?;
    }
    let mut bytes = renderer.render_runtime();
    if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
        bytes = frame;
    }
    let captured_size = (renderer.width(), renderer.height());
    if resized_for_capture {
        renderer.resize_display(original_size.0, original_size.1, original_scale);
    }
    Ok((bytes, captured_size.0, captured_size.1))
}
