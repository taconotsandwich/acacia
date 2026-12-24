use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::CursorLockMode;
use acacia_ecs::Resource;

/// Cursor rendering mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorMode {
    /// Use hardware cursor (OS composites at monitor refresh rate).
    Auto = 0,
    /// Render cursor as a screen-space sprite (engine draws it).
    ForceSoftware = 1,
}

impl CursorMode {
    /// Convert from a raw `u8`, defaulting to [`CursorMode::Auto`] for unknown values.
    pub fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Auto,
            1 => Self::ForceSoftware,
            _ => Self::Auto,
        }
    }
}

macro_rules! define_cursor_icons {
    ($($(#[$attribute:meta])* $variant:ident = $number:literal,)+) => {
        /// The shape a window's pointer takes.
        ///
        /// This is the engine's own set rather than a backend's: a backend
        /// maps it onto whatever its platform calls the same shapes, so
        /// nothing above the backend names a platform cursor. `Hidden` is one
        /// of the shapes, not the absence of one, so a single decision covers
        /// everything the pointer looks like -- and a window whose pointer is
        /// hidden for another reason keeps it hidden, because only a change
        /// into or out of `Hidden` touches visibility.
        ///
        /// A shape's number is the byte the C ABI carries it as and the value
        /// of its C# `CursorIcon` twin. The set grows as platforms gain
        /// shapes worth naming, so a `match` outside this crate needs a
        /// wildcard arm, and a backend shows the default shape for one it has
        /// not mapped.
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[non_exhaustive]
        #[repr(u8)]
        pub enum CursorIcon {
            $($(#[$attribute])* $variant = $number,)+
        }

        impl CursorIcon {
            /// Every shape, in the order of their numbers.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];
        }
    };
}

define_cursor_icons! {
    /// The platform's ordinary pointer, usually an arrow.
    #[default]
    Default = 0,
    /// A pointing hand, over something a click activates.
    Pointer = 1,
    /// An I-beam, over text that can be selected or edited.
    Text = 2,
    /// A cross, for picking a precise point.
    Crosshair = 3,
    /// Arrows in four directions, over something that can be moved.
    Move = 4,
    /// An open hand, over something that can be grabbed.
    Grab = 5,
    /// A closed hand, while something is held.
    Grabbing = 6,
    /// A barred circle, where the action is not allowed.
    NotAllowed = 7,
    /// The platform's busy sign: the game cannot take input.
    Wait = 8,
    /// The ordinary pointer with a busy sign: the game works and still
    /// takes input.
    Progress = 9,
    /// The ordinary pointer with a question mark, over something that
    /// explains itself.
    Help = 10,
    /// A horizontal double arrow, over an edge that moves left and right.
    EwResize = 11,
    /// A vertical double arrow, over an edge that moves up and down.
    NsResize = 12,
    /// A diagonal double arrow, over a top-right or bottom-left corner.
    NeswResize = 13,
    /// A diagonal double arrow, over a top-left or bottom-right corner.
    NwseResize = 14,
    /// A horizontal double arrow split by a bar, over a column divider.
    ColResize = 15,
    /// A vertical double arrow split by a bar, over a row divider.
    RowResize = 16,
    /// No pointer at all.
    Hidden = 17,
}

/// A picture a window's pointer takes instead of one of the
/// [`CursorIcon`] shapes.
///
/// The pixels are straight-alpha RGBA8, rows top to bottom, which is what the
/// platforms take a cursor in. The hotspot is the pixel that points, counted
/// from the top-left corner. [`WindowCursorImage::new`] is the way to build
/// one: it refuses what no platform would show and keeps the hotspot on the
/// picture, so a backend can hand the result over unchecked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowCursorImage {
    pub rgba: Arc<[u8]>,
    pub width: u16,
    pub height: u16,
    pub hotspot: [u16; 2],
}

impl WindowCursorImage {
    /// The widest and tallest picture a cursor may be. Platforms differ in
    /// what they draw past this, so the engine promises no more than it.
    pub const MAX_SIZE: u16 = 256;

    /// A cursor picture, or `None` when it is empty, larger than
    /// [`Self::MAX_SIZE`] on a side, or `rgba` does not hold exactly four
    /// bytes for each pixel. A hotspot off the picture moves to its nearest
    /// edge.
    pub fn new(rgba: Arc<[u8]>, width: u16, height: u16, hotspot: [u16; 2]) -> Option<Self> {
        let sized = (1..=Self::MAX_SIZE).contains(&width) && (1..=Self::MAX_SIZE).contains(&height);
        if !sized || rgba.len() != usize::from(width) * usize::from(height) * 4 {
            return None;
        }
        Some(Self {
            rgba,
            width,
            height,
            hotspot: [hotspot[0].min(width - 1), hotspot[1].min(height - 1)],
        })
    }
}

/// A cursor appearance request placed on an input context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CursorRequest {
    Icon(CursorIcon),
    Image {
        image: WindowCursorImage,
        fallback: CursorIcon,
    },
}

/// Resolved cursor shape/image for one window, owned by the input system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowCursorState {
    pub icon: CursorIcon,
    pub image: Option<WindowCursorImage>,
    pub dirty: bool,
}

/// Tracks the resolved window cursor state. Owned by `acacia-input`, applied to windows.
pub struct CursorState {
    /// Runtime texture handle (0 = default OS cursor).
    pub texture_handle: u64,
    /// Hotspot offset in pixel coordinates from top-left.
    pub hotspot: (f32, f32),
    /// Rendering mode.
    pub mode: CursorMode,
    /// Lock mode.
    pub lock_mode: CursorLockMode,
    /// Whether visibility or lock_mode changed since last consumed.
    pub dirty: bool,
    /// Whether the cursor should be visible.
    pub visible: bool,
    /// Resolved per-window cursor icon/image state.
    windows: BTreeMap<u64, WindowCursorState>,
}

impl CursorState {
    pub fn new() -> Self {
        Self {
            texture_handle: 0,
            hotspot: (0.0, 0.0),
            mode: CursorMode::Auto,
            lock_mode: CursorLockMode::None,
            dirty: false,
            visible: true,
            windows: BTreeMap::new(),
        }
    }

    /// Set a custom cursor texture with hotspot and rendering mode.
    pub fn set_custom(&mut self, texture_handle: u64, hotspot_x: f32, hotspot_y: f32, mode: u8) {
        self.texture_handle = texture_handle;
        self.hotspot = (hotspot_x, hotspot_y);
        self.mode = CursorMode::from_u8(mode);
        self.dirty = true;
    }

    /// Reset to the default OS cursor.
    pub fn reset(&mut self) {
        self.texture_handle = 0;
        self.hotspot = (0.0, 0.0);
        self.mode = CursorMode::Auto;
        self.dirty = true;
    }

    /// Resolve a window's desired cursor appearance from the winning context request.
    /// Returns `true` if the resolved appearance changed for this window.
    pub fn set_window_appearance(&mut self, window: u64, request: Option<&CursorRequest>, custom_images: bool) -> bool {
        let (icon, image) = match request {
            None => (CursorIcon::Default, None),
            Some(CursorRequest::Icon(icon)) => (*icon, None),
            Some(CursorRequest::Image { image, fallback }) => {
                if custom_images {
                    (CursorIcon::Default, Some(image.clone()))
                } else {
                    (*fallback, None)
                }
            }
        };
        let entry = self.windows.entry(window).or_default();
        if entry.icon == icon && entry.image == image {
            return false;
        }
        entry.icon = icon;
        entry.image = image;
        entry.dirty = true;
        true
    }

    /// Forces `window` back to the default OS cursor and marks it dirty so
    /// platform backends receive an explicit reset when requested by script.
    pub fn reset_window_appearance(&mut self, window: u64) {
        let entry = self.windows.entry(window).or_default();
        entry.icon = CursorIcon::Default;
        entry.image = None;
        entry.dirty = true;
    }

    /// Current resolved appearance for `window`.
    pub fn window_appearance(&self, window: u64) -> Option<&WindowCursorState> {
        self.windows.get(&window)
    }

    /// Drain all dirty window cursor appearance changes.
    /// Returns `(window, icon, image, was_dirty)` for every tracked window and
    /// clears dirty flags. Windows backed by `WindowState` compare against live
    /// window cursor state; headless windows without `WindowState` emit when dirty.
    pub fn drain_window_appearances_with_dirty(&mut self) -> Vec<(u64, CursorIcon, Option<WindowCursorImage>, bool)> {
        self.windows
            .iter_mut()
            .map(|(&window, state)| {
                let dirty = state.dirty;
                state.dirty = false;
                (window, state.icon, state.image.clone(), dirty)
            })
            .collect()
    }

    pub fn take_window_appearances(&mut self) -> Vec<(u64, CursorIcon, Option<WindowCursorImage>)> {
        let mut out = Vec::new();
        for (&window, state) in &mut self.windows {
            if state.dirty {
                state.dirty = false;
                out.push((window, state.icon, state.image.clone()));
            }
        }
        out
    }

    /// Take a dirty appearance update for one specific `window`, if any.
    pub fn take_window_appearance(&mut self, window: u64) -> Option<(CursorIcon, Option<WindowCursorImage>)> {
        let state = self.windows.get_mut(&window).filter(|state| state.dirty)?;
        state.dirty = false;
        Some((state.icon, state.image.clone()))
    }

    /// Record what appearance the window backend holds for `window`.
    pub fn report_window_appearance(&mut self, window: u64, icon: CursorIcon, image: Option<WindowCursorImage>) {
        let entry = self.windows.entry(window).or_default();
        if !entry.dirty {
            entry.icon = icon;
            entry.image = image;
        }
    }
}

impl Default for CursorState {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for CursorState {}

#[cfg(test)]
#[path = "tests/cursor/mod.rs"]
mod tests;
