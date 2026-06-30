use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::{ComponentHandle, SharedString};

use crate::dock;
use crate::dock::bind::DockState;
use crate::{EditorBridge, MainWindow};

#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportViewMode;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportViewMode;

use super::surface_sync::sync_hierarchies_surfaces;
use super::{
    request_viewport_frames, FLOATING_WINDOWS, VIEWPORT_SETTLE_FRAME_REQUESTS,
    VIEWPORT_SINGLE_FRAME_REQUEST,
};

pub(super) fn is_known_viewport_context_kind(kind: &str) -> bool {
    kind == "world"
}

pub(super) fn set_viewport_context_kind_surfaces(window: &MainWindow, kind: &str) {
    let value = SharedString::from(kind);
    window
        .global::<EditorBridge>()
        .set_viewport_context_kind(value.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_viewport_context_kind(value.clone());
        }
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

pub(super) fn sync_viewport_frame_surfaces(window: &MainWindow, frame: slint::Image) {
    window
        .global::<EditorBridge>()
        .set_viewport_frame(frame.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_viewport_frame(frame.clone());
        }
    });
}

pub(super) fn sync_viewport_view_mode(window: &MainWindow, mode: ViewportViewMode) {
    window
        .global::<EditorBridge>()
        .set_viewport_view_mode(mode.index());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_viewport_view_mode(mode.index());
        }
    });
}

pub(super) fn sync_asset_preview_frame_surfaces(window: &MainWindow, frame: slint::Image) {
    window
        .global::<EditorBridge>()
        .set_asset_preview_frame(frame.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_asset_preview_frame(frame.clone());
        }
    });
}

pub(super) fn sync_game_view_frame_surfaces(window: &MainWindow, frame: slint::Image) {
    window
        .global::<EditorBridge>()
        .set_game_view_frame(frame.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_game_view_frame(frame.clone());
        }
    });
}

pub(super) fn restore_viewport_authoring_surface(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    request_viewport_frames(viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
    let mut dock = dock.borrow_mut();
    if dock.select_panel(crate::dock::registry::VIEWPORT) {
        dock.push_models(window);
        dock.save();
    }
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
    FLOATING_WINDOWS.with(|cell| {
        cell.borrow()
            .iter()
            .find_map(|floating| {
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
    })
}
