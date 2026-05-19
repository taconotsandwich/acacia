//! Configuration resource for Screen-Space Reflections.

use acacia_ecs::Resource;

/// Configuration for Screen-Space Reflections.
#[derive(Debug, Clone)]
pub struct SsrConfig {
    /// Maximum ray march steps.
    pub max_steps: u32,
    /// Thickness threshold for depth comparison.
    pub thickness: f32,
    /// Maximum ray travel distance in view space.
    pub max_distance: f32,
    /// Whether SSR is enabled.
    pub enabled: bool,
}

impl Resource for SsrConfig {}

impl Default for SsrConfig {
    fn default() -> Self {
        Self {
            max_steps: 64,
            thickness: 0.1,
            max_distance: 100.0,
            enabled: true,
        }
    }
}
