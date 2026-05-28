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
    /// Blend weight applied to reprojected history during temporal
    /// accumulation: `out = mix(current_ssr, history_ssr, history_weight)`.
    /// Clamped to `[0, 1)` (1.0 would freeze on stale history). Reflections are
    /// view-dependent and lag more than AO, so this defaults lower than the
    /// SSAO weight. Only used when a valid prior-frame history exists; the first
    /// frame and single-frame runs are unaffected.
    pub history_weight: f32,
}

impl Resource for SsrConfig {}

impl Default for SsrConfig {
    fn default() -> Self {
        Self {
            max_steps: 64,
            thickness: 0.1,
            max_distance: 100.0,
            enabled: true,
            history_weight: 0.85,
        }
    }
}
