//! The grid overlay: the cell outlines of every selected tilemap in the 2D
//! view, rectangles, diamonds or hexagons by its projection, in the guide
//! color.

use acacia_core::engine::ToGlam;
use acacia_ecs::{Active, WorldTransform2D};
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewGuidePainter, WorldViewSurface,
    resolve_world_view_asset,
};
use acacia_editor_theme::viewport::rgba_u8;
use acacia_render2d::PixelsPerUnit;
use acacia_tilemap::Tilemap2D;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;

use super::geometry::grid_edges;

/// Draws the selected tilemaps' cell outlines.
struct TileGrid;

impl WorldViewExtension for TileGrid {
    fn draw_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        if context.info.surface != WorldViewSurface::Editor || context.info.view_mode != ViewportViewMode::D2 {
            return;
        }
        let Some(view) = context.projection.rect_2d() else {
            return;
        };
        let world = context.world;
        let ppu = world
            .get_resource::<PixelsPerUnit>()
            .map(|ppu| *ppu)
            .unwrap_or_default();
        let width = context.info.scale_factor as f32;
        let color = rgba_u8(context.info.palette.guide(false));
        world.for_each_instance::<Tilemap2D>(Active, |entity, tilemap| {
            if !context.is_selected(entity) {
                return;
            }
            let Some(transform) = world.get_component::<WorldTransform2D>(entity) else {
                return;
            };
            let Some(tileset) = resolve_world_view_asset(world, tilemap.tileset_handle()) else {
                return;
            };
            let ppu = ppu.0.abs().max(f32::EPSILON);
            for (from, to) in grid_edges(transform.position().to_glam(), tilemap, &tileset, ppu, view) {
                let projection = context.projection;
                if let (Some(from), Some(to)) = (
                    projection.screen_point(from.extend(0.0)),
                    projection.screen_point(to.extend(0.0)),
                ) {
                    painter.screen_line(from, to, width, color);
                }
            }
        });
    }
}

const TILE_GRID: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap",
    order: 51,
    create: || Box::new(TileGrid),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILE_GRID);
}

#[cfg(test)]
#[path = "../tests/world_view/grid.rs"]
mod tests;
