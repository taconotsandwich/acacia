use acacia_editor::panels;
use slint::{ComponentHandle, SharedString};

use crate::{AssetPreviewContract, EditorBridge, GameViewContract, MainWindow, ViewportContract};

use crate::viewport_contract::ViewportViewMode;

use super::floating_windows::FloatingWindows;

pub(super) fn is_known_viewport_context_kind(kind: &str) -> bool {
    kind == "world"
}

pub(super) fn set_viewport_context_kind_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    kind: &str,
) {
    let value = SharedString::from(kind);
    window
        .global::<EditorBridge>()
        .set_viewport_context_kind(value.clone());
    floating_windows.for_each(|floating| {
        floating
            .global::<EditorBridge>()
            .set_viewport_context_kind(value.clone());
    });
}

pub(super) fn sync_viewport_frame_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    frame: slint::Image,
    overlay: slint::Image,
) {
    let viewport = window.global::<ViewportContract>();
    viewport.set_viewport_frame(frame.clone());
    viewport.set_viewport_overlay_frame(overlay.clone());
    floating_windows.for_each(|floating| {
        let viewport = floating.global::<ViewportContract>();
        viewport.set_viewport_frame(frame.clone());
        viewport.set_viewport_overlay_frame(overlay.clone());
    });
}

pub(super) fn sync_viewport_view_mode(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    mode: ViewportViewMode,
) {
    window
        .global::<ViewportContract>()
        .set_viewport_view_mode(mode.index());
    floating_windows.for_each(|floating| {
        floating
            .global::<ViewportContract>()
            .set_viewport_view_mode(mode.index());
    });
}

pub(super) fn sync_active_tool_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    tool: i32,
) {
    window.global::<ViewportContract>().set_active_tool(tool);
    floating_windows.for_each(|floating| {
        floating.global::<ViewportContract>().set_active_tool(tool);
    });
}

pub(super) fn sync_asset_preview_frame_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    frame: slint::Image,
    overlay: slint::Image,
) {
    // The rendered texture's natural pixel size lets the panel undo the Image's
    // `contain` letterbox when it maps a preview click to a texture coordinate.
    let size = frame.size();
    let render_width = size.width as f32;
    let render_height = size.height as f32;
    let preview = window.global::<AssetPreviewContract>();
    preview.set_asset_preview_frame(frame.clone());
    preview.set_asset_preview_overlay_frame(overlay.clone());
    preview.set_asset_preview_render_width(render_width);
    preview.set_asset_preview_render_height(render_height);
    floating_windows.for_each(|floating| {
        let preview = floating.global::<AssetPreviewContract>();
        preview.set_asset_preview_frame(frame.clone());
        preview.set_asset_preview_overlay_frame(overlay.clone());
        preview.set_asset_preview_render_width(render_width);
        preview.set_asset_preview_render_height(render_height);
    });
}

pub(super) fn sync_game_view_frame_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    frame: slint::Image,
) {
    window
        .global::<GameViewContract>()
        .set_game_view_frame(frame.clone());
    floating_windows.for_each(|floating| {
        floating
            .global::<GameViewContract>()
            .set_game_view_frame(frame.clone());
    });
}

pub(super) fn surface_metrics(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    panel_id: &str,
) -> Option<acacia_editor_host::game_view_metrics::RenderBufferMetrics> {
    use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
    // A detached panel owns its measurement, even if the hidden main-window
    // instance still reports its previous dimensions.
    let floating = floating_windows.find_map(|floating| {
        (floating.get_panel_id() == panel_id).then(|| {
            let (width, height) = match panel_id {
                panels::GAME_VIEW => {
                    let panel = floating.global::<GameViewContract>();
                    (
                        panel.get_game_view_px_width(),
                        panel.get_game_view_px_height(),
                    )
                }
                panels::ASSET_PREVIEW => {
                    let panel = floating.global::<AssetPreviewContract>();
                    (
                        panel.get_asset_preview_px_width(),
                        panel.get_asset_preview_px_height(),
                    )
                }
                _ => {
                    let panel = floating.global::<ViewportContract>();
                    (
                        panel.get_viewport_px_width(),
                        panel.get_viewport_px_height(),
                    )
                }
            };
            RenderBufferMetrics::from_logical(width, height, floating.window().scale_factor())
        })
    });
    if let Some(metrics) = floating {
        return metrics;
    }
    let (width, height) = match panel_id {
        panels::GAME_VIEW => {
            let panel = window.global::<GameViewContract>();
            (
                panel.get_game_view_px_width(),
                panel.get_game_view_px_height(),
            )
        }
        panels::ASSET_PREVIEW => {
            let panel = window.global::<AssetPreviewContract>();
            (
                panel.get_asset_preview_px_width(),
                panel.get_asset_preview_px_height(),
            )
        }
        panels::VIEWPORT => {
            let panel = window.global::<ViewportContract>();
            (
                panel.get_viewport_px_width(),
                panel.get_viewport_px_height(),
            )
        }
        _ => return None,
    };
    RenderBufferMetrics::from_logical(width, height, window.window().scale_factor())
}
