//! The tilemaps' part of the World View's debug and startup stats.

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{IncludeInactive, Phase, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_gpu::TextureStore;
use acacia_loader::AssetServer;
use acacia_render::RenderOutputPreparers;
use acacia_render2d::camera_selection::{Render2DView, render2d_view};
use acacia_tilemap::{Tilemap2D, TilemapPreparedFrame, TilemapRenderResources, Tileset};

/// What the 2D cameras' tilemap output prepared this frame.
#[derive(Default)]
struct TileOutputCounters {
    tilemaps: usize,
    cells: usize,
    nonzero: usize,
    atlases: usize,
    viewable_atlases: usize,
}

impl Resource for TileOutputCounters {}

impl TileOutputCounters {
    fn apply(&self, stats: &mut ViewportDebugStats) {
        stats.prepared_tilemaps = self.tilemaps;
        stats.prepared_tile_cells = self.cells;
        stats.prepared_nonzero_tiles = self.nonzero;
        stats.prepared_tile_atlases = self.atlases;
        stats.prepared_tile_viewable_atlases = self.viewable_atlases;
    }
}

/// Install after the render plugins: their output preparation must finish
/// before the counters sample the buffers that output will draw.
fn install(app: &mut App) {
    app.add_resource(TileOutputCounters::default());
    app.add_exclusive_system(Phase::PreRender, reset);
    let mut preparers = app
        .world
        .remove_resource::<RenderOutputPreparers>()
        .unwrap_or_default();
    preparers.register(&["acacia::sprites", "acacia::world_sprites"], collect);
    app.world.insert_resource(preparers);
}

fn reset(world: &mut World) {
    *world.resource_mut::<TileOutputCounters>() = TileOutputCounters::default();
}

fn collect(world: &mut World) {
    if !matches!(render2d_view(world), Some(Render2DView::Camera2D(_))) {
        return;
    }
    let output = {
        let Some(frame) = world.get_resource::<TilemapPreparedFrame>() else {
            return;
        };
        TileOutputCounters {
            tilemaps: frame.len(),
            cells: frame
                .tilemaps
                .iter()
                .map(|tilemap| tilemap.visible_cell_count())
                .sum(),
            nonzero: frame
                .tilemaps
                .iter()
                .flat_map(|tilemap| tilemap.tile_buffer.iter())
                .filter(|tile| tile[1] != 0)
                .count(),
            atlases: frame
                .tilemaps
                .iter()
                .filter(|tilemap| tilemap.atlas_texture.is_some())
                .count(),
            viewable_atlases: viewable_tile_atlases(world),
        }
    };
    let total = world.resource_mut::<TileOutputCounters>();
    total.tilemaps += output.tilemaps;
    total.cells += output.cells;
    total.nonzero += output.nonzero;
    total.atlases += output.atlases;
    total.viewable_atlases += output.viewable_atlases;
}

/// The tilemap atlases of the prepared tile frame that the texture store can
/// bind.
fn viewable_tile_atlases(world: &World) -> usize {
    let (Some(frame), Some(textures)) = (
        world.get_resource::<TilemapPreparedFrame>(),
        world.get_resource::<TextureStore>(),
    ) else {
        return 0;
    };
    frame
        .tilemaps
        .iter()
        .filter_map(|tilemap| tilemap.atlas_texture)
        .filter(|texture| textures.view(*texture).is_ok())
        .count()
}

/// Counts the world's tilemaps and what their output prepared. It runs
/// before the sprite stats: its startup walk only counts tilemaps, and the
/// sprite walk is skipped once either finds a viewable atlas.
struct TileStats;

impl WorldViewExtension for TileStats {
    fn install_counters(&self, app: &mut App) {
        install(app);
    }

    fn debug_stats(
        &self,
        world: &World,
        _status: WorldViewAssetStatus,
        stats: &mut ViewportDebugStats,
    ) {
        stats.tilemap_render_resources = world.get_resource::<TilemapRenderResources>().is_some();
        let server = world.get_resource::<AssetServer>();
        world.for_each_instance::<Tilemap2D>(IncludeInactive, |_, tilemap| {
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
                    .and_then(|server| server.get_handle::<Tileset>(tileset_id))
                    .and_then(|handle| handle.get())
                    .is_some();
            if loaded {
                stats.tile_loaded += 1;
            }
        });
        if let Some(counters) = world.get_resource::<TileOutputCounters>() {
            counters.apply(stats);
        }
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        if stats.startup_assets_settled() {
            return;
        }
        if let Some(counters) = world.get_resource::<TileOutputCounters>() {
            stats.prepared_tile_viewable_atlases = counters.viewable_atlases;
        }
        if stats.startup_atlases_viewable() {
            return;
        }
        if stats.asset_preload_tilesets > 0 {
            world.for_each_instance::<Tilemap2D>(IncludeInactive, |_, _| {
                stats.tilemaps += 1;
            });
        }
    }
}

const TILE_STATS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap",
    order: 40,
    create: || Box::new(TileStats),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILE_STATS);
}
