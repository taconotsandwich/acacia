//! Debug overlays and runtime render toggles for the terrain renderer.
//!
//! Spec the design notes §11 `terrain_debug.wgsl` and §15
//! "regression snapshot — LOD color visualization". The LOD-color
//! overlay tints each clipmap ring with a distinct colour band so
//! geometry seams pop out visually. Useful for debugging the
//! clipmap math (`compute_clipmap_state` + `snap_to_grid`) and the
//! ring vertex layout, neither of which is verifiable in software
//! rasterisation (see spec §15 "Verification Boundary").
//!
//! Lives in its own file per spec §14 ("Crate Structure"). The
//! actual `RenderFeature` impl is in `render.rs` alongside the
//! GBuffer and shadow features so they share the
//! `set_execute_with_world` pattern; this module only owns the
//! toggle Resource and the public re-exports.

use acacia_ecs::Resource;

/// Resource controlling the optional debug LOD-color overlay.
///
/// Absent or `lod_overlay == false` means the
/// `TerrainDebugLodFeature` short-circuits in its `build` step, so
/// a release build never executes the debug pipeline by accident.
/// The default-constructed value has the overlay off.
#[derive(Debug, Default, Clone, Copy)]
pub struct TerrainDebugSettings {
    /// When `true`, render the LOD-color overlay over the
    /// swapchain output. Spec §15 "regression snapshot": each
    /// ring is drawn in a distinct colour band so geometry seams
    /// pop out visually. The pixel-exact reference snapshot lives
    /// outside the crate (manual capture per spec verification
    /// boundary).
    pub lod_overlay: bool,
}

impl Resource for TerrainDebugSettings {}

impl TerrainDebugSettings {
    /// Construct settings with the LOD overlay forced on. Editor
    /// playmode toggles this via the inspector; runtime games
    /// should use [`Self::default`].
    pub const fn lod_overlay_enabled() -> Self {
        Self { lod_overlay: true }
    }
}

/// Runtime knobs for the terrain GBuffer shader variants.
///
/// Two shader features ship fully wired on the GPU side but stay
/// behind an off-by-default toggle so the cheaper planar / no-overlay
/// paths remain the production default:
///
/// - **Triplanar projection** (spec §5 / §11): when on, the GBuffer
///   fragment shader projects layer textures along the world XY / XZ
///   / YZ planes and blends by surface normal — keeping texture detail
///   consistent on steep slopes at the cost of three samples per layer
///   instead of one. The `threshold` parameter is the `abs(normal.y)`
///   above which the fragment falls back to the planar XZ sample, and
///   `sharpness` is the `pow()` exponent applied to the per-axis
///   weights so the dominant plane wins more aggressively.
/// - **Inline DEBUG_LOD overlay** (spec §11 `TERRAIN_DEBUG_LOD`):
///   when on, the GBuffer fragment shader mixes the final albedo with
///   a per-LOD-ring tint at 30% / 70% so geometry seams pop out without
///   losing underlying terrain shading. Distinct from the dedicated
///   `terrain_debug.wgsl` replacement pipeline gated by
///   [`TerrainDebugSettings::lod_overlay`].
///
/// `TerrainRenderPlugin` installs this resource defaulted to
/// "production-safe" values (everything off, spec-default thresholds).
/// Toggle features at runtime by writing the resource:
///
/// ```ignore
/// use acacia_terrain::TerrainRenderSettings;
/// world.insert_resource(TerrainRenderSettings {
///     enable_triplanar: true,
///     triplanar_threshold: 0.5,
///     triplanar_sharpness: 4.0,
///     debug_lod_overlay: false,
/// });
/// ```
///
/// The next frame's `draw_terrain_passes` call picks up the new values
/// when it builds the per-terrain `TerrainFrameUniform`.
#[derive(Debug, Clone, Copy)]
pub struct TerrainRenderSettings {
    /// Toggle the triplanar GBuffer fragment-shader path. `false`
    /// (default) keeps the planar XZ sample for every fragment —
    /// matches the spec's "off by default" production guidance.
    pub enable_triplanar: bool,
    /// `abs(normal.y)` above which the fragment falls back to the
    /// planar XZ sample even when `enable_triplanar` is `true`.
    /// Spec default `0.5`.
    pub triplanar_threshold: f32,
    /// `pow(blend, sharpness)` exponent applied to the per-axis
    /// triplanar weights. Spec range 3–8; default `4.0`.
    pub triplanar_sharpness: f32,
    /// Toggle the inline DEBUG_LOD overlay in the GBuffer fragment
    /// shader. `false` (default) keeps the production shading path.
    pub debug_lod_overlay: bool,
}

impl Default for TerrainRenderSettings {
    fn default() -> Self {
        // Spec §5 / §11 defaults: everything off, thresholds at the
        // spec-recommended midpoints (`0.5` slope cutoff, `4.0`
        // sharpness exponent). Holding these constants in sync with
        // the GBuffer pipeline keeps the production path stable when
        // a future user inserts the resource with only one field
        // changed (Rust's struct-update / `..Default::default()`).
        Self {
            enable_triplanar: false,
            triplanar_threshold: 0.5,
            triplanar_sharpness: 4.0,
            debug_lod_overlay: false,
        }
    }
}

impl Resource for TerrainRenderSettings {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_overlay_off() {
        let settings = TerrainDebugSettings::default();
        assert!(!settings.lod_overlay);
    }

    #[test]
    fn lod_overlay_enabled_sets_flag_on() {
        let settings = TerrainDebugSettings::lod_overlay_enabled();
        assert!(settings.lod_overlay);
    }

    #[test]
    fn render_settings_default_matches_spec() {
        // Spec §5 / §11: triplanar off, threshold 0.5, sharpness 4.0,
        // debug overlay off. These values must stay in sync with the
        // hardcoded fallbacks in `render::draw_terrain_passes` for
        // the case where the resource is somehow absent.
        let settings = TerrainRenderSettings::default();
        assert!(!settings.enable_triplanar);
        assert_eq!(settings.triplanar_threshold, 0.5);
        assert_eq!(settings.triplanar_sharpness, 4.0);
        assert!(!settings.debug_lod_overlay);
    }
}
