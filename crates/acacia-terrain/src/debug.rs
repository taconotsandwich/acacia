//! Debug overlays for the terrain renderer.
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
}
