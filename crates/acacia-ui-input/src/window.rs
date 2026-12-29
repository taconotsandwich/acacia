//! UI hover cursor request resolution for `acacia-input`'s cursor ownership.
//!
//! UI never writes directly to window cursor commands. Instead, hit-testing
//! determines whether UI claims pointer cursor ownership (`owns_pointer`) and
//! which cursor icon or cached image it requests on the UI context. Plain
//! `cursor: auto` over non-splitter elements leaves `owns_pointer = false` so
//! lower-priority contexts such as `ScriptCursor` (`Cursor.SetCursor`) remain
//! active.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, AssetRef, TextureRef};
use acacia_image::Texture;
use acacia_input_core::cursor::{CursorIcon, CursorRequest, WindowCursorImage};
use acacia_loader::AssetServer;
use acacia_ui_style::Cursor;
use acacia_window::WindowId;

use super::*;

/// Last UI hover cursor ownership/request per window so `LateUpdate` context
/// refreshes preserve the settled hover cursor without re-hit-testing.
#[derive(Default)]
pub(super) struct UIReportedCursors {
    windows: HashMap<WindowId, (bool, Option<CursorRequest>)>,
}

impl acacia_ecs::Resource for UIReportedCursors {}

impl UIReportedCursors {
    pub(super) fn set(&mut self, window: WindowId, owns_pointer: bool, cursor: Option<CursorRequest>) {
        self.windows.insert(window, (owns_pointer, cursor));
    }

    pub(super) fn get(&self, window: WindowId) -> (bool, Option<CursorRequest>) {
        self.windows.get(&window).cloned().unwrap_or((false, None))
    }

    pub(super) fn retain_windows(&mut self, active: &[WindowId]) {
        self.windows.retain(|window, _| active.contains(window));
    }
}

/// Cursor pictures already converted for UI cursor requests, keyed by asset
/// id and deduplicated by `Arc::ptr_eq` on `Texture`.
#[derive(Default)]
pub(crate) struct UICursorPictures {
    converted: HashMap<AssetId, ConvertedPicture>,
}

impl acacia_ecs::Resource for UICursorPictures {}

struct ConvertedPicture {
    texture: Arc<Texture>,
    rgba: Option<(Arc<[u8]>, u16, u16)>,
}

/// Resolves `(owns_pointer, cursor_request)` for the topmost UI node bound to
/// the pointer.
pub(super) fn window_cursor_request(
    world: &World,
    state: &MountedUIInstance,
    node: Entity,
) -> (bool, Option<CursorRequest>) {
    let cursor = state.style(world, node).cursor.clone();
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    match &cursor {
        Cursor::Auto => {
            if controls::split::is_split(view, node) && !is_within_disabled_control(view, node) {
                let icon = if controls::split::axis(view, node) == 0 {
                    CursorIcon::ColResize
                } else {
                    CursorIcon::RowResize
                };
                (true, Some(CursorRequest::Icon(icon)))
            } else {
                (false, None)
            }
        }
        Cursor::Image(image) => {
            let fallback = fallback_icon(view, node, &image.fallback);
            let hotspot = image.hotspot.map_or([0, 0], |[x, y]| [x as u16, y as u16]);
            if let Some((rgba, width, height)) = load_cursor_image(world, &image.url)
                && let Some(cursor_image) = WindowCursorImage::new(rgba, width, height, hotspot)
            {
                (
                    true,
                    Some(CursorRequest::Image {
                        image: cursor_image,
                        fallback,
                    }),
                )
            } else {
                (true, Some(CursorRequest::Icon(fallback)))
            }
        }
        other => (true, Some(CursorRequest::Icon(fallback_icon(view, node, other)))),
    }
}

fn load_cursor_image(world: &World, key: &str) -> Option<(Arc<[u8]>, u16, u16)> {
    let (id, texture) = {
        let server = world.get_resource::<AssetServer>()?;
        let handle = server.load_key::<Texture>(key).ok()?;
        (handle.id(), handle.get()?)
    };
    if let Some(cache) = world.get_resource::<UICursorPictures>()
        && let Some(cached) = cache.converted.get(&id)
        && Arc::ptr_eq(&cached.texture, &texture)
    {
        return cached.rgba.clone();
    }
    let texture_ref = TextureRef::from(AssetRef::<Texture>::new(id));
    let rgba = acacia_render::resolve_rgba8_pixels(world, texture_ref, u32::from(WindowCursorImage::MAX_SIZE))
        .ok()
        .and_then(|pixels| {
            let width = u16::try_from(pixels.width).ok()?;
            let height = u16::try_from(pixels.height).ok()?;
            Some((pixels.rgba, width, height))
        });
    if let Some(mut cache) = world.resources().borrow_mut::<UICursorPictures>() {
        cache.converted.insert(
            id,
            ConvertedPicture {
                texture,
                rgba: rgba.clone(),
            },
        );
    }
    rgba
}

fn fallback_icon(view: UITreeView<'_, '_>, node: Entity, cursor: &Cursor) -> CursorIcon {
    match cursor {
        Cursor::Auto if controls::split::is_split(view, node) && !is_within_disabled_control(view, node) => {
            if controls::split::axis(view, node) == 0 {
                CursorIcon::ColResize
            } else {
                CursorIcon::RowResize
            }
        }
        Cursor::Auto | Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Move => CursorIcon::Move,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Wait => CursorIcon::Wait,
        Cursor::Progress => CursorIcon::Progress,
        Cursor::Help => CursorIcon::Help,
        Cursor::EwResize => CursorIcon::EwResize,
        Cursor::NsResize => CursorIcon::NsResize,
        Cursor::NeswResize => CursorIcon::NeswResize,
        Cursor::NwseResize => CursorIcon::NwseResize,
        Cursor::ColResize => CursorIcon::ColResize,
        Cursor::RowResize => CursorIcon::RowResize,
        Cursor::CursorNone => CursorIcon::Hidden,
        Cursor::Image(image) => fallback_icon(view, node, &image.fallback),
    }
}
