use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_gpu::TextureHandle;
use acacia_render::RenderOutputPreparers;
use acacia_render2d::{camera_selection::render2d_view, SpritePreparedFrame};

use crate::viewport_contract::ViewportDebugStats;

#[derive(Default)]
pub(super) struct OutputCounters {
    prepared_atlases: usize,
    prepared_placeholder_atlases: usize,
    pub(super) prepared_viewable_atlases: usize,
    #[cfg(feature = "editor-package-acacia-tilemap")]
    tiles: TileCounters,
    #[cfg(feature = "editor-package-acacia-tilemap")]
    pub(super) prepared_tile_viewable_atlases: usize,
}

impl Resource for OutputCounters {}

#[cfg(feature = "editor-package-acacia-tilemap")]
#[derive(Default)]
struct TileCounters {
    tilemaps: usize,
    cells: usize,
    nonzero: usize,
    atlases: usize,
}

impl OutputCounters {
    pub(super) fn apply(&self, stats: &mut ViewportDebugStats) {
        stats.prepared_atlases = self.prepared_atlases;
        stats.prepared_placeholder_atlases = self.prepared_placeholder_atlases;
        stats.prepared_viewable_atlases = self.prepared_viewable_atlases;
        #[cfg(feature = "editor-package-acacia-tilemap")]
        {
            stats.prepared_tilemaps = self.tiles.tilemaps;
            stats.prepared_tile_cells = self.tiles.cells;
            stats.prepared_nonzero_tiles = self.tiles.nonzero;
            stats.prepared_tile_atlases = self.tiles.atlases;
            stats.prepared_tile_viewable_atlases = self.prepared_tile_viewable_atlases;
        }
    }
}

/// Install after the render plugins: their output preparation must finish
/// before the counters sample the buffers that output will draw.
pub(super) fn install(app: &mut App) {
    app.add_resource(OutputCounters::default());
    app.add_exclusive_system(Phase::PreRender, reset);
    let mut preparers = app
        .world
        .remove_resource::<RenderOutputPreparers>()
        .unwrap_or_default();
    preparers.register(&["acacia::render2d", "acacia::world_sprites"], collect);
    app.world.insert_resource(preparers);
}

fn reset(world: &mut World) {
    *world.resource_mut::<OutputCounters>() = OutputCounters::default();
}

fn collect(world: &mut World) {
    let view = render2d_view(world);
    if view.is_none() {
        return;
    }
    let mut output = OutputCounters::default();
    if let Some(frame) = world.get_resource::<SpritePreparedFrame>() {
        output.prepared_atlases = frame.atlases.len();
        output.prepared_placeholder_atlases = frame
            .atlases
            .iter()
            .filter(|atlas| atlas.texture == TextureHandle::PLACEHOLDER)
            .count();
        output.prepared_viewable_atlases = super::viewable_sprite_atlases(world);
    }
    #[cfg(feature = "editor-package-acacia-tilemap")]
    if matches!(
        view,
        Some(acacia_render2d::camera_selection::Render2DView::Camera2D(_))
    ) {
        if let Some(frame) = world.get_resource::<acacia_tilemap::TilemapPreparedFrame>() {
            output.tiles.tilemaps = frame.len();
            output.tiles.cells = frame
                .tilemaps
                .iter()
                .map(|tilemap| tilemap.visible_cell_count())
                .sum();
            output.tiles.nonzero = frame
                .tilemaps
                .iter()
                .flat_map(|tilemap| tilemap.tile_buffer.iter())
                .filter(|tile| tile[1] != 0)
                .count();
            output.tiles.atlases = frame
                .tilemaps
                .iter()
                .filter(|tilemap| tilemap.atlas_texture.is_some())
                .count();
            output.prepared_tile_viewable_atlases = super::viewable_tile_atlases(world);
        }
    }
    let total = world.resource_mut::<OutputCounters>();
    total.prepared_atlases += output.prepared_atlases;
    total.prepared_placeholder_atlases += output.prepared_placeholder_atlases;
    total.prepared_viewable_atlases += output.prepared_viewable_atlases;
    #[cfg(feature = "editor-package-acacia-tilemap")]
    {
        total.tiles.tilemaps += output.tiles.tilemaps;
        total.tiles.cells += output.tiles.cells;
        total.tiles.nonzero += output.tiles.nonzero;
        total.tiles.atlases += output.tiles.atlases;
        total.prepared_tile_viewable_atlases += output.prepared_tile_viewable_atlases;
    }
}
