//! Cross-crate engine plumbing for application timing, settings and launch values that sits outside the game
//! script API.

pub use crate::launch_values::{LaunchKey, LaunchValuesState, PublishedValue, parse_assignment};
pub use crate::time::TimeState;

/// Decode a wire byte into [`FrameUpdateMode`](crate::FrameUpdateMode).
pub fn frame_update_mode_from_u8(value: u8) -> Option<crate::FrameUpdateMode> {
    crate::FrameUpdateMode::from_u8(value)
}

/// Decode a wire byte into [`FrameRenderMode`](crate::FrameRenderMode).
pub fn frame_render_mode_from_u8(value: u8) -> Option<crate::FrameRenderMode> {
    crate::FrameRenderMode::from_u8(value)
}

/// The wire byte of [`PresentMode`](crate::PresentMode): `0 = On`, `1 = Off`,
/// `2 = Adaptive`, `3 = Mailbox`, as C# `Acacia.Engine.Window.PresentMode`.
pub const fn present_mode_as_u8(mode: crate::PresentMode) -> u8 {
    mode.as_u8()
}

/// Decode a wire byte into [`PresentMode`](crate::PresentMode).
pub const fn present_mode_from_u8(value: u8) -> Option<crate::PresentMode> {
    crate::PresentMode::from_u8(value)
}
