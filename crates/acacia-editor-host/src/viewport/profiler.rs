use acacia_app::{ProfilerConfigRes, ProfilerStateRes};
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_gpu::TextureHandle;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_gpu::TextureStore;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_loader::AssetServer;
use acacia_profiler::{trace_export::export_chrome_trace, ProfilerSnapshot};

use super::ViewportRenderer;
use crate::viewport_contract::ViewportDebugStats;
use acacia_ecs::IncludeInactive;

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
                summaries: Vec::new(),
                selected_detail: None,
            },
        }
    }

    pub fn debug_stats(&self) -> ViewportDebugStats {
        let world = &self.app.world;
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        let server = world.get_resource::<AssetServer>();
        let asset_status = self.viewport_asset_status();
        let mut global_transforms_2d = 0;
        world.for_each_instance::<acacia_ecs::GlobalTransform2D>(IncludeInactive, |_, _| {
            global_transforms_2d += 1;
        });
        #[cfg_attr(not(feature = "editor-package-acacia-rendering2d"), allow(unused_mut))]
        let mut stats = ViewportDebugStats {
            global_transforms_2d,
            fullscreen_pipeline: world
                .get_resource::<acacia_post::FullscreenPipelineRes>()
                .is_some(),
            asset_preload_sprites: asset_status.sprites,
            asset_preload_anim_clips: asset_status.anim_clips,
            asset_preload_tilesets: asset_status.tilesets,
            asset_preload_tile_data: asset_status.tile_data,
            asset_loading: asset_status.loading,
            asset_failed: asset_status.failed,
            asset_missing: asset_status.missing,
            readback_pending: self.pending_readback.is_some(),
            completed_readbacks: self.completed_readbacks,
            ..Default::default()
        };
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        {
            world.for_each_instance::<acacia_render2d::Camera2D>(IncludeInactive, |_, _| {
                stats.cameras_2d += 1;
            });
            stats.collected_sprites = acacia_render2d::collect_sprites(world).sprites.len();
            stats.sprite_render_resources = world
                .get_resource::<acacia_render2d::SpriteRenderResources>()
                .is_some();
            stats.sprite_view_buffer = world
                .get_resource::<acacia_render2d::view_uniform::SpriteViewBuffer>()
                .is_some();
            stats.sprite_prepared_frame = world
                .get_resource::<acacia_render2d::SpritePreparedFrame>()
                .is_some();
            stats.sprite_instance_buffer = world
                .get_resource::<acacia_render2d::SpriteInstanceBuffer>()
                .is_some();
            #[cfg(feature = "editor-package-acacia-tilemap")]
            {
                stats.prepared_tilemaps = world
                    .get_resource::<acacia_tilemap::TilemapPreparedFrame>()
                    .map(|frame| frame.len())
                    .unwrap_or_default();
                stats.tilemap_render_resources = world
                    .get_resource::<acacia_tilemap::TilemapRenderResources>()
                    .is_some();
            }
        }
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        {
            if let Some(frame) = world.get_resource::<acacia_render2d::SpritePreparedFrame>() {
                stats.prepared_sprites = frame.sprites.len();
                stats.prepared_atlases = frame.atlases.len();
                stats.prepared_placeholder_atlases = frame
                    .atlases
                    .iter()
                    .filter(|atlas| atlas.texture == TextureHandle::PLACEHOLDER)
                    .count();
                stats.prepared_alpha_max = frame
                    .sprites
                    .iter()
                    .map(|sprite| sprite.instance.color[3])
                    .max()
                    .unwrap_or_default();
                if let Some(sprite) = frame.sprites.first() {
                    stats.first_sprite_x = sprite.instance.affine2_row0[2];
                    stats.first_sprite_y = sprite.instance.affine2_row1[2];
                }
                if let Some(textures) = world.get_resource::<TextureStore>() {
                    stats.prepared_viewable_atlases = frame
                        .atlases
                        .iter()
                        .filter(|atlas| textures.view(atlas.texture).is_ok())
                        .count();
                }
            }
            #[cfg(feature = "editor-package-acacia-tilemap")]
            {
                if let Some(frame) = world.get_resource::<acacia_tilemap::TilemapPreparedFrame>() {
                    stats.prepared_tile_cells = frame
                        .tilemaps
                        .iter()
                        .map(|tilemap| tilemap.visible_cell_count())
                        .sum();
                    stats.prepared_nonzero_tiles = frame
                        .tilemaps
                        .iter()
                        .flat_map(|tilemap| tilemap.tile_buffer.iter())
                        .filter(|tile| tile[1] != 0)
                        .count();
                    stats.prepared_tile_atlases = frame
                        .tilemaps
                        .iter()
                        .filter(|tilemap| tilemap.atlas_texture.is_some())
                        .count();
                    if let Some(textures) = world.get_resource::<TextureStore>() {
                        stats.prepared_tile_viewable_atlases = frame
                            .tilemaps
                            .iter()
                            .filter_map(|tilemap| tilemap.atlas_texture)
                            .filter(|texture| textures.view(*texture).is_ok())
                            .count();
                    }
                }
            }

            world.for_each_instance::<acacia_render2d::SpriteRenderer>(
                IncludeInactive,
                |_, renderer| {
                    stats.sprite_renderers += 1;
                    let id = renderer.sprite.id();
                    if server
                        .as_ref()
                        .is_some_and(|server| server.has_catalog_entry(id))
                    {
                        stats.sprite_catalog_hits += 1;
                    }
                    let loaded = renderer.sprite.get().is_some()
                        || server
                            .as_ref()
                            .and_then(|server| server.get_handle::<acacia_render2d::Sprite>(id))
                            .and_then(|handle| handle.get())
                            .is_some();
                    if loaded {
                        stats.sprite_loaded += 1;
                    }
                },
            );

            #[cfg(feature = "editor-package-acacia-tilemap")]
            {
                world.for_each_instance::<acacia_tilemap::Tilemap2D>(
                    IncludeInactive,
                    |_, tilemap| {
                        stats.tilemaps += 1;
                        let tileset_id = tilemap.tileset().id();
                        if server
                            .as_ref()
                            .is_some_and(|server| server.has_catalog_entry(tileset_id))
                        {
                            stats.tile_catalog_hits += 1;
                        }
                        let loaded = tilemap.tileset().get().is_some()
                            || server
                                .as_ref()
                                .and_then(|server| {
                                    server.get_handle::<acacia_tilemap::Tileset>(tileset_id)
                                })
                                .and_then(|handle| handle.get())
                                .is_some();
                        if loaded {
                            stats.tile_loaded += 1;
                        }
                    },
                );
            }
        }
        stats
    }

    /// Enable or disable per-frame profiler collection (the panel's "Profiling"
    /// toggle). When off, `profiler_finalize` skips collection and the ring buffer
    /// freezes at its last captured frame.
    pub fn set_profiling_enabled(&mut self, on: bool) {
        if let Some(config) = self.app.world.get_resource_mut::<ProfilerConfigRes>() {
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
            Some(state) => export_chrome_trace(&state.0),
            None => String::new(),
        }
    }
}
