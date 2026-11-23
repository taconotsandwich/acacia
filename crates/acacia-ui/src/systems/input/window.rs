//! What shape or picture a frame of routing leaves the window's pointer in.
//!
//! A cursor is one answer per window rather than per canvas: the canvases on
//! the window are asked topmost first, the first one the pointer is bound to
//! answers, and the window is asked for the shape or picture only when it
//! differs from the one it holds --
//! a window is told what to become, not told again every frame what it already
//! is. Text input is the window's other per-frame answer and belongs to the
//! field that has focus, so `text_edit::sync_window_text_input` states it.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_image::{ImageFormat, Texture};
use acacia_loader::AssetServer;
use acacia_ui_style::Cursor;
use acacia_window::{
    PointerCapabilities, WindowCommands, WindowCursorIcon, WindowCursorImage, WindowState, Windows,
};

use super::*;

/// What a window's pointer is asked to take: a shape, and a picture to draw
/// instead wherever the picture can be drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct UiWindowCursor {
    /// The shape, which is also what shows while the picture loads and
    /// wherever it cannot be drawn.
    pub(super) icon: WindowCursorIcon,
    pub(super) picture: Option<CursorPicture>,
}

/// A picture `cursor` names: the catalog key it loads from and the pixel that
/// points.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CursorPicture {
    key: String,
    hotspot: [u16; 2],
}

/// What the pointer takes over `node`.
///
/// `cursor` inherits, so the element the pointer is on already carries the
/// answer its ancestors gave it and nothing walks the tree again. A hotspot
/// left unstated is the picture's top-left pixel.
pub(super) fn window_cursor(state: &MountedUiInstance, node: u32) -> UiWindowCursor {
    let cursor = &state.style(node).cursor;
    let picture = match cursor {
        Cursor::Image(image) => Some(CursorPicture {
            key: image.url.clone(),
            // Saturating: the parser admits no negative hotspot, and the
            // window keeps one past the far edge on the picture.
            hotspot: image.hotspot.map_or([0, 0], |[x, y]| [x as u16, y as u16]),
        }),
        _ => None,
    };
    UiWindowCursor {
        icon: cursor_icon(state, node, cursor),
        picture,
    }
}

/// The shape `cursor` names over `node`.
///
/// `auto` is a preference not stated rather than a shape, so it reads as the
/// platform's own pointer -- the same thing `default` names deliberately. A
/// picture's shape is its fallback.
fn cursor_icon(state: &MountedUiInstance, node: u32, cursor: &Cursor) -> WindowCursorIcon {
    match cursor {
        Cursor::Auto
            if controls::split::is_split(state.view(), node)
                && !is_within_disabled_control(state.view(), node) =>
        {
            if controls::split::axis(state.view(), node) == 0 {
                WindowCursorIcon::ColResize
            } else {
                WindowCursorIcon::RowResize
            }
        }
        Cursor::Auto | Cursor::Default => WindowCursorIcon::Default,
        Cursor::Pointer => WindowCursorIcon::Pointer,
        Cursor::Text => WindowCursorIcon::Text,
        Cursor::Crosshair => WindowCursorIcon::Crosshair,
        Cursor::Move => WindowCursorIcon::Move,
        Cursor::Grab => WindowCursorIcon::Grab,
        Cursor::Grabbing => WindowCursorIcon::Grabbing,
        Cursor::NotAllowed => WindowCursorIcon::NotAllowed,
        Cursor::Wait => WindowCursorIcon::Wait,
        Cursor::Progress => WindowCursorIcon::Progress,
        Cursor::Help => WindowCursorIcon::Help,
        Cursor::EwResize => WindowCursorIcon::EwResize,
        Cursor::NsResize => WindowCursorIcon::NsResize,
        Cursor::NeswResize => WindowCursorIcon::NeswResize,
        Cursor::NwseResize => WindowCursorIcon::NwseResize,
        Cursor::ColResize => WindowCursorIcon::ColResize,
        Cursor::RowResize => WindowCursorIcon::RowResize,
        Cursor::CursorNone => WindowCursorIcon::Hidden,
        Cursor::Image(image) => cursor_icon(state, node, &image.fallback),
    }
}

/// Ask `window` for `cursor`, and only when that is news.
///
/// The picture is asked for once it has loaded and the window can draw it;
/// until then, and wherever it never can, the window is asked for the shape.
pub(super) fn sync_window_cursor(world: &mut World, window: WindowId, cursor: &UiWindowCursor) {
    let picture = cursor
        .picture
        .as_ref()
        .and_then(|picture| drawable_picture(world, picture));
    let (icon, image) = current_cursor(world, window).unwrap_or_default();
    let Some(commands) = world.get_resource_mut::<WindowCommands>() else {
        return;
    };
    match picture {
        Some(picture) if image.as_ref() != Some(&picture) => {
            commands.set_cursor_image_for(window, picture);
        }
        Some(_) => {}
        None if image.is_some() || icon != cursor.icon => {
            commands.set_cursor_icon_for(window, cursor.icon);
        }
        None => {}
    }
}

/// The picture as the window would draw it, or `None` while it has not
/// loaded, where the window draws no pictures, and where it is not a picture
/// a window can draw: RGBA8, at most [`WindowCursorImage::MAX_SIZE`] a side.
fn drawable_picture(world: &mut World, picture: &CursorPicture) -> Option<WindowCursorImage> {
    let drawn = world
        .get_resource::<PointerCapabilities>()
        .is_some_and(|capabilities| capabilities.custom_images);
    if !drawn {
        return None;
    }
    let texture = {
        let server = world.get_resource::<AssetServer>()?;
        server.load_key::<Texture>(&picture.key).ok()?.get()?
    };
    if world.get_resource::<UiCursorPictures>().is_none() {
        world.insert_resource(UiCursorPictures::default());
    }
    let image = world
        .resource_mut::<UiCursorPictures>()
        .converted(&picture.key, texture)?;
    WindowCursorImage::new(image.rgba, image.width, image.height, picture.hotspot)
}

/// Cursor pictures already converted for a window, by catalog key.
///
/// A picture is asked of the window every frame the pointer stays over it,
/// and copying its pixels each time would cost more than the rest of the
/// routing pass. A texture that reloads under the same key is converted again.
#[derive(Default)]
pub(crate) struct UiCursorPictures {
    converted: HashMap<String, ConvertedPicture>,
}

impl acacia_ecs::Resource for UiCursorPictures {}

/// One texture as a cursor picture, or `None` where it cannot be one.
struct ConvertedPicture {
    texture: Arc<Texture>,
    image: Option<WindowCursorImage>,
}

impl UiCursorPictures {
    fn converted(&mut self, key: &str, texture: Arc<Texture>) -> Option<WindowCursorImage> {
        if let Some(converted) = self.converted.get(key)
            && Arc::ptr_eq(&converted.texture, &texture)
        {
            return converted.image.clone();
        }
        let image = cursor_picture(&texture);
        self.converted.insert(
            key.to_owned(),
            ConvertedPicture {
                texture,
                image: image.clone(),
            },
        );
        image
    }
}

/// `texture` as a cursor picture, checked before its pixels are copied.
fn cursor_picture(texture: &Texture) -> Option<WindowCursorImage> {
    let max = u32::from(WindowCursorImage::MAX_SIZE);
    if texture.format != ImageFormat::Rgba8 || texture.width > max || texture.height > max {
        return None;
    }
    WindowCursorImage::new(
        texture.data.as_slice().into(),
        texture.width as u16,
        texture.height as u16,
        [0, 0],
    )
}

/// The shape and picture `window`'s pointer holds right now. `None` when the
/// world knows of no such window, which is every headless test that never
/// built one.
fn current_cursor(
    world: &World,
    window: WindowId,
) -> Option<(WindowCursorIcon, Option<WindowCursorImage>)> {
    let held = |state: &WindowState| (state.cursor_icon, state.cursor_image.clone());
    let windows = world.get_resource::<Windows>();
    let known = windows
        .as_deref()
        .and_then(|windows| windows.get(window))
        .map(held);
    drop(windows);
    if known.is_some() {
        return known;
    }
    let state = world.get_resource::<WindowState>();
    let fallback = state
        .as_deref()
        .filter(|state| state.id == window)
        .map(held);
    drop(state);
    fallback
}
