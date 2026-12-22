//! Per-app configuration for snapshot interpolation.

use acacia_core::Resource;

/// How far behind the server remote entities are shown.
///
/// One per `App`. Gameplay code may change it at runtime through
/// `ResMut<InterpolationConfig>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterpolationConfig {
    /// The delay in fixed ticks of the server. A longer delay hides more
    /// jitter and shows remote entities later.
    pub interpolation_delay: u32,
}

impl Default for InterpolationConfig {
    /// One tick: about 33 ms at 30 Hz and 16 ms at 60 Hz.
    fn default() -> Self {
        Self { interpolation_delay: 1 }
    }
}

impl Resource for InterpolationConfig {}

#[cfg(test)]
#[path = "../tests/interpolation/config/mod.rs"]
mod tests;
