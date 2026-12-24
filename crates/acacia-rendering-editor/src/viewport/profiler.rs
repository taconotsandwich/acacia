use acacia_app::{ProfilerConfigRes, ProfilerStateRes};
use acacia_profiler::{ProfilerSnapshot, ProfilerTarget, trace_export::export_chrome_trace};

use super::ViewportRenderer;
use acacia_editor_host::viewport_contract::ViewportDebugStats;

/// How many recent frames the profiler panel's timeline graph displays. The
/// underlying ring buffer keeps far more (`ProfilerConfig::ring_buffer_capacity`);
/// this only bounds how many bars the snapshot ships to the UI each tick.
const MAX_PROFILER_SUMMARIES: usize = 240;

impl ViewportRenderer {
    /// Build a profiler snapshot from the live engine's ring buffer.
    ///
    /// `selected` pins the detail view to a specific frame number; `None` follows
    /// the latest frame. Reads `ProfilerStateRes` straight from the world after
    /// `render()` has advanced the frame, mirroring the `GpuDevice`/`TextureStore`
    /// reads in `render()`.
    pub fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot {
        match self.app.world.get_resource::<ProfilerStateRes>() {
            Some(state) => state.0.snapshot(selected, MAX_PROFILER_SUMMARIES),
            None => ProfilerSnapshot {
                target: ProfilerTarget::EditorViewport,
                summaries: Vec::new(),
                selected_frame: None,
            },
        }
    }

    pub fn debug_stats(&self) -> ViewportDebugStats {
        let status = self.viewport_asset_status();
        let mut stats = ViewportDebugStats {
            asset_preload_sprites: status.sprites,
            asset_preload_anim_clips: status.anim_clips,
            asset_preload_tilesets: status.tilesets,
            asset_preload_tile_data: status.tile_data,
            asset_loading: status.loading,
            asset_failed: status.failed,
            asset_missing: status.missing,
            ..ViewportDebugStats::default()
        };
        for extension in &self.extensions {
            extension.debug_stats(&self.app.world, status, &mut stats);
        }
        stats.readback_pending = self.pending_readback.is_some();
        stats.completed_readbacks = self.completed_readbacks;
        stats
    }

    /// The fields of [`Self::debug_stats`] that
    /// [`viewport_needs_startup_render`](acacia_editor_host::render_coordinator::viewport_needs_startup_render)
    /// reads, each collected only while the ones before it leave the answer
    /// open. Every visible surface asks each tick, and the full walk visits
    /// every sprite and tile of its world.
    pub fn startup_stats(&self) -> ViewportDebugStats {
        let mut stats = ViewportDebugStats::default();
        for extension in &self.extensions {
            extension.startup_stats(&self.app.world, &mut stats);
        }
        stats
    }

    /// Enable or disable per-frame profiler collection (the panel's "Profiling"
    /// toggle). When off, `profiler_finalize` skips collection and the ring buffer
    /// freezes at its last captured frame.
    pub fn set_profiling_enabled(&mut self, on: bool) {
        if let Some(mut config) = self.app.world.get_resource_mut::<ProfilerConfigRes>() {
            config.0.enabled = on;
        }
    }

    pub fn profiling_enabled(&self) -> bool {
        self.app
            .world
            .get_resource::<ProfilerConfigRes>()
            .is_some_and(|config| config.0.enabled)
    }

    /// Export the captured frames as a Chrome/Perfetto trace JSON string.
    pub fn export_trace(&self) -> String {
        match self.app.world.get_resource::<ProfilerStateRes>() {
            Some(state) => export_chrome_trace(state.0.frames()),
            None => String::new(),
        }
    }
}
