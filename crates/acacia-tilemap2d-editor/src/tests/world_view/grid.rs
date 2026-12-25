use std::collections::HashMap;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, RectInt};
use acacia_ecs::{World, WorldTransform3D};
use acacia_editor_host::world_view::extensions::{WorldViewInfo, WorldViewProjection};
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::ViewportPalette;
use acacia_loader::Handle;
use acacia_tilemap::engine::tilemap2d::new_tileset_2d;
use acacia_tilemap::{TileCell2D, TilemapProjection, Tileset2D};
use glam::{IVec2, Mat4, UVec2, Vec2, Vec3};

use super::*;

/// A view of the world rectangle `[-10, 10]` that draws a world point at
/// its X and Y, as buffer pixels.
struct Flat;

impl WorldViewProjection for Flat {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        Some([-10.0, -10.0, 10.0, 10.0])
    }
    fn view_projection_3d(&self) -> Mat4 {
        Mat4::IDENTITY
    }
    fn screen_camera_preview_rect(&self) -> Option<(Entity, [u32; 4])> {
        None
    }
    fn screen_camera_rect(&self, _: Entity) -> Option<[u32; 4]> {
        None
    }
    fn viewport_frame_rect(&self) -> Option<[u32; 4]> {
        None
    }
    fn screen_point(&self, world: Vec3) -> Option<[f32; 2]> {
        Some([world.x, world.y])
    }
}

/// A painter that keeps the screen lines it is given.
#[derive(Default)]
struct Recording {
    lines: Vec<([f32; 2], [f32; 2], [u8; 4])>,
}

impl WorldViewGuidePainter for Recording {
    fn shows(&self, _: GizmoKind) -> bool {
        true
    }
    fn rectangle_2d(&mut self, _: [f32; 4], _: &WorldTransform2D, _: Vec2, _: [u8; 4]) {}
    fn rectangle_3d(&mut self, _: &WorldTransform3D, _: Vec2, _: Mat4, _: [u8; 4]) {}
    fn segment_3d(&mut self, _: Vec3, _: Vec3, _: Mat4, _: [u8; 4]) {}
    fn screen_rectangle(&mut self, _: [u32; 4], _: [u8; 4]) {}
    fn screen_line(&mut self, from: [f32; 2], to: [f32; 2], _: f32, color: [u8; 4]) {
        self.lines.push((from, to, color));
    }
    fn screen_disc(&mut self, _: [f32; 2], _: f32, _: [u8; 4]) {}
    fn screen_ring(&mut self, _: [f32; 2], _: f32, _: f32, _: [u8; 4]) {}
}

/// A world holding one 3 by 2 hexagonal tilemap of 32 px tiles, node
/// `"map"`, at `(1, 2)`.
fn scene() -> (World, HashMap<Entity, String>) {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let tileset = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        new_tileset_2d(Handle::new(AssetId::new()), UVec2::splat(32), Vec::new()),
    );
    let bounds = RectInt::new(IVec2::ZERO, IVec2::new(3, 2));
    let tilemap = Tilemap2D::with_tiles(
        tileset,
        Handle::new(AssetId::new()),
        bounds,
        SortLayer::new(0),
        SortOrder::new(0),
        vec![TileCell2D::EMPTY; 6],
    )
    .expect("one cell per bounds cell")
    .with_projection(TilemapProjection::Hexagonal)
    .with_hex_side_length(16);
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(1.0, 2.0), 0.0, Vec2::ONE),
    );
    (world, HashMap::from([(entity, "map".to_owned())]))
}

fn draw(world: &World, nodes: &HashMap<Entity, String>, selection: &[&str], view_mode: ViewportViewMode) -> Recording {
    let selection: Vec<String> = selection.iter().map(|node| (*node).to_owned()).collect();
    let context = WorldViewContext {
        world,
        info: WorldViewInfo {
            width: 400,
            height: 400,
            scale_factor: 1.0,
            surface: WorldViewSurface::Editor,
            view_mode,
            navigation_overlay_visible: false,
            palette: ViewportPalette::from_theme(),
        },
        selection: &selection,
        entity_to_node: nodes,
        projection: &Flat,
    };
    let mut painter = Recording::default();
    TileGrid.draw_guides(&context, &mut painter);
    painter
}

#[test]
fn a_selected_tilemap_outlines_its_cells_in_the_2d_view() {
    let (world, nodes) = scene();
    let painter = draw(&world, &nodes, &["map"], ViewportViewMode::D2);
    // Six hexagons of six edges, in the guide color.
    assert_eq!(painter.lines.len(), 36);
    let color = rgba_u8(ViewportPalette::from_theme().guide(false));
    assert!(painter.lines.iter().all(|&(_, _, line)| line == color));
    // Cell (0, 0)'s centre sits on the tilemap origin and its flat right
    // side half a tile right of it: 0.16 units at the default 100 ppu.
    let right = |&(from, to, _): &([f32; 2], [f32; 2], [u8; 4])| {
        from[0] == to[0] && (from[0] - 1.16).abs() < 1e-6 && (from[1] - 2.0).abs() < 0.1
    };
    assert_eq!(
        painter.lines.iter().filter(|line| right(line)).count(),
        2,
        "cell (0, 0) and cell (1, 0)"
    );
}

#[test]
fn unselected_tilemaps_and_the_3d_view_draw_no_grid() {
    let (world, nodes) = scene();
    assert!(draw(&world, &nodes, &[], ViewportViewMode::D2).lines.is_empty());
    assert!(draw(&world, &nodes, &["map"], ViewportViewMode::D3).lines.is_empty());
}
