//! What a phone's screen takes from a window and how it is turned: the safe
//! area, the display cutouts and the orientation.

use acacia_core::Rect;
use acacia_script_host::ctx::ScriptCtx;
use acacia_window::{ScreenOrientation, ScreenOrientations, WindowCommand, WindowError, WindowSafeArea, WindowState};

use super::Window;

impl Window {
    /// How far in from each edge the platform leaves the window free to
    /// draw, in physical pixels: what a notch, a rounded corner, a home
    /// indicator or a system bar covers lies outside it. A window nothing is
    /// drawn over, which is every desktop and web window, reads
    /// [`WindowSafeArea::NONE`]. `None` once the window is gone.
    pub fn safe_area(&self, ctx: &ScriptCtx<'_>) -> Option<WindowSafeArea> {
        self.read(ctx, |state| state.safe_area)
    }

    /// The parts of the window the display cannot show, a camera hole or a
    /// notch among them, as rectangles in physical pixels from the window's
    /// top-left corner. Android reports them. iOS has no call that names
    /// them and reads an empty list, so lay out by [`Self::safe_area`] there;
    /// a desktop or web window has none. `None` once the window is gone.
    pub fn display_cutouts(&self, ctx: &ScriptCtx<'_>) -> Option<Vec<Rect>> {
        self.read(ctx, |state| state.display_cutouts.clone())
    }

    /// How the window's screen is turned. On desktop and web, where no
    /// screen turns, it follows the window's shape:
    /// [`ScreenOrientation::LandscapeLeft`] when the window is at least as
    /// wide as it is tall, [`ScreenOrientation::Portrait`] otherwise. `None`
    /// once the window is gone.
    pub fn orientation(&self, ctx: &ScriptCtx<'_>) -> Option<ScreenOrientation> {
        self.read(ctx, WindowState::orientation)
    }

    /// The orientations the platform lets the window's screen turn to.
    /// Reports what is applied, so it stays [`ScreenOrientations::ALL`] on
    /// platforms that cannot hold a screen to an orientation, and a phone
    /// that widens a set it cannot hold exactly reads the wider one. `None`
    /// once the window is gone.
    pub fn allowed_orientations(&self, ctx: &ScriptCtx<'_>) -> Option<ScreenOrientations> {
        self.read(ctx, |state| state.allowed_orientations)
    }

    /// Hold the window's screen to the orientations in `allowed`.
    ///
    /// Refused with [`WindowError::EmptyOrientations`] for
    /// [`ScreenOrientations::NONE`], on every platform. Never fails because
    /// the platform lacks support: a platform that cannot hold a screen to
    /// an orientation, as desktop and web cannot, logs a warning once and
    /// leaves [`Self::allowed_orientations`] at [`ScreenOrientations::ALL`].
    pub fn set_allowed_orientations(
        &self,
        ctx: &mut ScriptCtx<'_>,
        allowed: ScreenOrientations,
    ) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetAllowedOrientations { id: self.id, allowed })
    }
}

#[cfg(test)]
#[path = "../tests/window_screen.rs"]
mod tests;
