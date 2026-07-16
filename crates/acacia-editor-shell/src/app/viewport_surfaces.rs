use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::{ComponentHandle, SharedString};

use crate::dock;
use crate::dock::bind::DockState;
use crate::{EditorBridge, MainWindow};

use crate::viewport_contract::ViewportViewMode;

use super::dock_floating::{find_floating_window_map, for_each_floating_window};
use super::surface_sync::sync_hierarchies_surfaces;
use super::{
    request_viewport_frames, VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST,
};

pub(super) fn is_known_viewport_context_kind(kind: &str) -> bool {
    kind == "world"
}

pub(super) fn set_viewport_context_kind_surfaces(window: &MainWindow, kind: &str) {
    let value = SharedString::from(kind);
    window
        .global::<EditorBridge>()
        .set_viewport_context_kind(value.clone());
    for_each_floating_window(|floating| {
        floating
            .global::<EditorBridge>()
            .set_viewport_context_kind(value.clone());
    });
}

pub(super) fn sync_viewport_context_from_dock(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let context = dock
        .borrow()
        .selected_hierarchy_context()
        .map(str::to_string);
    let Some(context) = context else {
        return;
    };
    set_viewport_context_kind_surfaces(window, context.as_str());
    let snapshot = host.borrow().service().snapshot();
    sync_hierarchies_surfaces(window, &snapshot);
    request_viewport_frames(viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
}

pub(super) fn sync_viewport_frame_surfaces(
    window: &MainWindow,
    frame: slint::Image,
    overlay: slint::Image,
) {
    let bridge = window.global::<EditorBridge>();
    bridge.set_viewport_frame(frame.clone());
    bridge.set_viewport_overlay_frame(overlay.clone());
    for_each_floating_window(|floating| {
        let bridge = floating.global::<EditorBridge>();
        bridge.set_viewport_frame(frame.clone());
        bridge.set_viewport_overlay_frame(overlay.clone());
    });
}

pub(super) fn sync_viewport_view_mode(window: &MainWindow, mode: ViewportViewMode) {
    window
        .global::<EditorBridge>()
        .set_viewport_view_mode(mode.index());
    for_each_floating_window(|floating| {
        floating
            .global::<EditorBridge>()
            .set_viewport_view_mode(mode.index());
    });
}

pub(super) fn sync_asset_preview_frame_surfaces(
    window: &MainWindow,
    frame: slint::Image,
    overlay: slint::Image,
) {
    // The rendered texture's natural pixel size lets the panel undo the Image's
    // `contain` letterbox when it maps a preview click to a texture coordinate.
    let size = frame.size();
    let render_width = size.width as f32;
    let render_height = size.height as f32;
    let bridge = window.global::<EditorBridge>();
    bridge.set_asset_preview_frame(frame.clone());
    bridge.set_asset_preview_overlay_frame(overlay.clone());
    bridge.set_asset_preview_render_width(render_width);
    bridge.set_asset_preview_render_height(render_height);
    for_each_floating_window(|floating| {
        let bridge = floating.global::<EditorBridge>();
        bridge.set_asset_preview_frame(frame.clone());
        bridge.set_asset_preview_overlay_frame(overlay.clone());
        bridge.set_asset_preview_render_width(render_width);
        bridge.set_asset_preview_render_height(render_height);
    });
}

pub(super) fn sync_game_view_frame_surfaces(window: &MainWindow, frame: slint::Image) {
    window
        .global::<EditorBridge>()
        .set_game_view_frame(frame.clone());
    for_each_floating_window(|floating| {
        floating
            .global::<EditorBridge>()
            .set_game_view_frame(frame.clone());
    });
}

/// Refresh the authoring Viewport's pixels after leaving play mode. Does NOT
/// switch the dock's active tab: Play is what steers the dock to Game View on
/// entry (see `on_enter_play`), so Stop must not steal back whatever tab
/// (Viewport or Game View) the user has active -- forcibly reselecting
/// Viewport here was the tab-stealing half of finding E17.
pub(super) fn restore_viewport_authoring_surface(viewport_frame_requests: &Rc<RefCell<u8>>) {
    request_viewport_frames(viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
}

pub(super) fn viewport_size_from_surfaces(window: &MainWindow) -> (f32, f32) {
    surface_size_from_surfaces(window, dock::registry::VIEWPORT)
}

pub(super) fn asset_preview_size_from_surfaces(window: &MainWindow) -> (f32, f32) {
    surface_size_from_surfaces(window, dock::registry::ASSET_PREVIEW)
}

pub(super) fn game_view_size_from_surfaces(window: &MainWindow) -> (f32, f32) {
    surface_size_from_surfaces(window, dock::registry::GAME_VIEW)
}

fn surface_size_from_surfaces(window: &MainWindow, panel_id: &str) -> (f32, f32) {
    let bridge = window.global::<EditorBridge>();
    let main = if panel_id == dock::registry::GAME_VIEW {
        (
            bridge.get_game_view_px_width(),
            bridge.get_game_view_px_height(),
        )
    } else if panel_id == dock::registry::ASSET_PREVIEW {
        (
            bridge.get_asset_preview_px_width(),
            bridge.get_asset_preview_px_height(),
        )
    } else if panel_id == dock::registry::VIEWPORT {
        (
            bridge.get_viewport_px_width(),
            bridge.get_viewport_px_height(),
        )
    } else {
        (0.0, 0.0)
    };
    if main.0 >= 1.0 && main.1 >= 1.0 {
        return main;
    }
    find_floating_window_map(|floating| {
        let panel = floating.get_panel_id();
        if panel != panel_id {
            return None;
        }
        let bridge = floating.global::<EditorBridge>();
        let size = if panel_id == dock::registry::GAME_VIEW {
            (
                bridge.get_game_view_px_width(),
                bridge.get_game_view_px_height(),
            )
        } else if panel_id == dock::registry::ASSET_PREVIEW {
            (
                bridge.get_asset_preview_px_width(),
                bridge.get_asset_preview_px_height(),
            )
        } else {
            (
                bridge.get_viewport_px_width(),
                bridge.get_viewport_px_height(),
            )
        };
        (size.0 >= 1.0 && size.1 >= 1.0).then_some(size)
    })
    .unwrap_or(main)
}
