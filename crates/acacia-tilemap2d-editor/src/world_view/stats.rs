//! The tilemaps' part of the World View's debug and startup stats.

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, install_2d_output_counters,
    tally_world_view_asset_handle,
};
use acacia_gpu::TextureStore;
use acacia_loader::AssetServer;
use acacia_render2d::camera_selection::{Render2DView, render_2d_view};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{Tilemap2D, TilemapPreparedFrame, TilemapRenderResources, Tileset2D};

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
    install_2d_output_counters::<TileOutputCounters>(app, reset, collect);
}

fn reset(world: &mut World) {
    *world.resource_mut::<TileOutputCounters>() = TileOutputCounters::default();
}

fn collect(world: &mut World) {
    if !matches!(render_2d_view(world), Some(Render2DView::Camera2D(_))) {
        return;
    }
    let output = {
        let Some(frame) = world.get_resource::<TilemapPreparedFrame>() else {
            return;
        };
        TileOutputCounters {
            tilemaps: frame.len(),
            cells: frame.tilemaps.iter().map(|tilemap| tilemap.visible_cell_count()).sum(),
            nonzero: frame
                .tilemaps
                .iter()
                .filter_map(|prepared| {
                    world
                        .get_component::<Tilemap2D>(prepared.entity)
                        .map(|tilemap| prepared.occupied_cell_count(&tilemap))
                })
                .sum(),
            atlases: frame
                .tilemaps
                .iter()
                .filter(|tilemap| tilemap.atlas_texture.is_some())
                .count(),
            viewable_atlases: viewable_tile_atlases(world),
        }
    };
    let mut total = world.resource_mut::<TileOutputCounters>();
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

    fn debug_stats(&self, world: &World, _status: WorldViewAssetStatus, stats: &mut ViewportDebugStats) {
        stats.tilemap_render_resources = world.get_resource::<TilemapRenderResources>().is_some();
        let server = world.get_resource::<AssetServer>();
        world.for_each_instance::<Tilemap2D>(IncludeInactive, |_, tilemap| {
            stats.tilemaps += 1;
            tally_world_view_asset_handle::<Tileset2D>(
                server.as_deref(),
                tilemap.tileset_handle(),
                &mut stats.tile_catalog_hits,
                &mut stats.tile_loaded,
            );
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

#[cfg(test)]
#[path = "../tests/world_view/stats.rs"]
mod tests;
