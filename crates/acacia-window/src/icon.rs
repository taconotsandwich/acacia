//! Runtime window icon pixel payloads and per-window pending icon requests.
//!
//! A script asks for a window icon by [`TextureRef`], passing
//! [`TextureRef::nil()`] to restore the platform default icon. A host with
//! `acacia-rendering` installs a resolver that turns pending texture references
//! into RGBA8 [`WindowIconImage`]s and queues [`WindowCommand::SetIcon`] for
//! the window backend. Runtime window icons apply on Windows and Linux X11;
//! macOS, Wayland, web, and mobile backends ignore them and log a warning once.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::{TextureKind, TextureRef};
use acacia_ecs::{Resource, World};

use crate::{WindowCommands, WindowError, WindowId, Windows};

/// Straight-alpha RGBA8 pixels for a window's operating-system icon, rows top
/// to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowIconImage {
    pub rgba: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

impl WindowIconImage {
    /// Widest and tallest icon side accepted from a script texture.
    pub const MAX_SIZE: u32 = 1024;

    /// Build a validated window icon image, or `None` when empty, larger than
    /// [`Self::MAX_SIZE`] on a side, or `rgba` does not hold four bytes per
    /// pixel.
    pub fn new(rgba: Arc<[u8]>, width: u32, height: u32) -> Option<Self> {
        let sized = (1..=Self::MAX_SIZE).contains(&width) && (1..=Self::MAX_SIZE).contains(&height);
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if !sized || rgba.len() != expected {
            return None;
        }
        Some(Self { rgba, width, height })
    }
}

/// Pending and active script window icon references, and whether the host
/// installed the `acacia-rendering` resolver that decodes them.
#[derive(Debug, Default)]
pub struct WindowIcons {
    resolver_installed: bool,
    textures: BTreeMap<WindowId, TextureRef>,
    pending: BTreeMap<WindowId, TextureRef>,
}

impl Resource for WindowIcons {}

impl WindowIcons {
    /// Mark that the host installed the system that resolves window icons from
    /// texture references.
    pub fn enable_resolver(&mut self) {
        self.resolver_installed = true;
    }

    /// Whether the host installed the window icon pixel resolver.
    pub fn has_resolver(&self) -> bool {
        self.resolver_installed
    }

    /// Record `texture` as `window`'s requested icon. A nil reference clears
    /// the slot and any pending resolution.
    pub fn set_texture(&mut self, window: WindowId, texture: TextureRef) {
        if texture.is_nil() {
            self.textures.remove(&window);
            self.pending.remove(&window);
        } else {
            self.textures.insert(window, texture);
            self.pending.insert(window, texture);
        }
    }

    /// Texture reference currently held for `window`, or [`TextureRef::nil()`].
    pub fn texture(&self, window: WindowId) -> TextureRef {
        self.textures.get(&window).copied().unwrap_or_else(TextureRef::nil)
    }

    /// Every window's active texture reference, keyed by window id.
    pub fn textures(&self) -> &BTreeMap<WindowId, TextureRef> {
        &self.textures
    }

    /// Whether any window has an unresolved icon texture reference.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Snapshot of windows whose icon texture still needs pixel resolution.
    pub fn pending(&self) -> Vec<(WindowId, TextureRef)> {
        self.pending.iter().map(|(&id, &texture)| (id, texture)).collect()
    }

    /// Mark `window`'s pending resolution finished if it still refers to
    /// `texture`, leaving newer requests intact.
    pub fn finish_pending(&mut self, window: WindowId, texture: TextureRef) {
        if self.pending.get(&window).is_some_and(|current| *current == texture) {
            self.pending.remove(&window);
        }
    }

    /// Drop any active or pending icon state for a closed window.
    pub fn remove_window(&mut self, window: WindowId) {
        self.textures.remove(&window);
        self.pending.remove(&window);
    }
}

/// A window icon request that [`check_set_window_icon`] accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckedWindowIcon {
    window: WindowId,
    texture: TextureRef,
}

impl CheckedWindowIcon {
    pub fn window(&self) -> WindowId {
        self.window
    }

    pub fn texture(&self) -> TextureRef {
        self.texture
    }

    /// Whether this request restores the platform default icon.
    pub fn is_clear(&self) -> bool {
        self.texture.is_nil()
    }
}

/// Pure value check for a window icon request: refuses render texture kinds
/// that hold no CPU pixels.
pub fn check_set_window_icon_values(texture: TextureRef) -> Result<(), WindowError> {
    if let Some(kind @ (TextureKind::RuntimeRenderTexture | TextureKind::RenderTexture)) = texture.kind() {
        return Err(WindowError::UnsupportedWindowIcon(format!(
            "a {kind:?} texture holds no CPU pixels and cannot be a window icon"
        )));
    }
    Ok(())
}

/// Check a window icon request against its value, `windows`, and whether the
/// host installed the `acacia-rendering` pixel resolver.
///
/// [`TextureRef::nil()`] restores the platform default icon and succeeds even
/// without `acacia-rendering`.
pub fn check_set_window_icon(
    windows: &Windows,
    resolver_installed: bool,
    id: WindowId,
    texture: TextureRef,
) -> Result<CheckedWindowIcon, WindowError> {
    check_set_window_icon_values(texture)?;
    if !windows.contains(id) {
        return Err(WindowError::UnknownWindow(id));
    }
    if !texture.is_nil() && !resolver_installed {
        return Err(WindowError::RenderingUnavailable);
    }
    Ok(CheckedWindowIcon { window: id, texture })
}

/// Apply `checked` through `with_commands` and `with_icons`, calling
/// `with_commands` first so a missing `WindowCommands` resource fails before
/// `WindowIcons` is mutated.
///
/// Both [`set_window_icon`] and `acacia-window-script`'s `Window::set_icon`
/// route through this single apply helper.
pub fn apply_set_window_icon<C>(
    ctx: &mut C,
    checked: CheckedWindowIcon,
    with_commands: impl FnOnce(&mut C, &mut dyn FnMut(&mut WindowCommands)) -> Result<(), WindowError>,
    with_icons: impl FnOnce(&mut C, &mut dyn FnMut(&mut WindowIcons)),
) -> Result<(), WindowError> {
    with_commands(ctx, &mut |commands| {
        if checked.is_clear() {
            commands.set_icon_for(checked.window, None);
        }
    })?;
    with_icons(ctx, &mut |icons| icons.set_texture(checked.window, checked.texture));
    Ok(())
}

/// Check and apply a script window icon request on `world`.
///
/// Runtime window icons apply on Windows and Linux X11; macOS, Wayland, web,
/// and mobile backends ignore the request and log a warning once.
pub fn set_window_icon(world: &mut World, id: WindowId, texture: TextureRef) -> Result<(), WindowError> {
    check_set_window_icon_values(texture)?;
    let resolver_installed = world
        .get_resource::<WindowIcons>()
        .as_deref()
        .is_some_and(WindowIcons::has_resolver);
    let checked = {
        let windows = world
            .get_resource::<Windows>()
            .ok_or(WindowError::MissingResource("Windows"))?;
        check_set_window_icon(&windows, resolver_installed, id, texture)?
    };
    apply_set_window_icon(
        world,
        checked,
        |world, apply| {
            let mut commands = world
                .get_resource_mut::<WindowCommands>()
                .ok_or(WindowError::MissingResource("WindowCommands"))?;
            apply(&mut commands);
            Ok(())
        },
        |world, apply| {
            if let Some(mut icons) = world.get_resource_mut::<WindowIcons>() {
                apply(&mut icons);
            }
        },
    )
}

#[cfg(test)]
#[path = "tests/icon.rs"]
mod tests;
