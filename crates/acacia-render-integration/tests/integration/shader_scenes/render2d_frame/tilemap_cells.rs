//! Tilemap cells drawn from the resident GPU cell grid, pixel for pixel
//! against the order the CPU used to pack them in: row-major over the
//! visible range for orthogonal layers, back-to-front for isometric ones
//! (ascending `gx + gy`, then `gy`, then `gx`), and row by row for staggered
//! and hexagonal ones, a column-staggered row's unshifted columns before its
//! shifted ones; empty cells left out. Staggered and hexagonal cells sit at
//! the centres the tilemap's own cell math gives them.
//!
//! Every tile is one solid block of the atlas and is drawn at least twice
//! the size of its cell's step, so neighbours overlap, also along an
//! isometric diagonal, and every quad edge lies on a pixel edge. A pixel
//! shows the last tile the order draws over its centre, or the clear
//! colour; in the tint scenes a translucent tint blends over the cells drawn
//! before it. The tile must match exactly; its colour may differ by 2 levels
//! per channel, the most an sRGB decode and encode round trip moves it.

use acacia_app::{App, FrameExecution, Time};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Rect, RectInt, Vector2Int};
use acacia_ecs::Entity;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_loader::Handle;
use acacia_render::{AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, engine::RhiRenderGraph};
use acacia_render2d::{AcaciaSpritesFeature, Camera2D, TextureAtlas};
use acacia_rhi::{BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureFormat};
use acacia_shader_test_support::{SIZE, loaded, texture};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{
    TileAnimationFrame, TileCell2D, TileData2D, TileDef2D, TileRange, Tilemap2D, TilemapPreparedFrame,
    TilemapProjection, Tileset2D,
};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use glam::{IVec2, UVec2, Vec2};

use super::{RENDER2D_REGISTRIES, render2d_app};

/// Side of one solid atlas block, in pixels.
const BLOCK: u32 = 8;
/// Static tiles; tile `k` draws block `k`.
const STATIC_TILES: u32 = 48;
/// A tile animating through the images of tiles 1 and 2, half a second each.
const ANIMATED: u32 = STATIC_TILES;
/// The animated tile's own block, which it never shows.
const ANIMATED_BLOCK: u32 = 63;
const CLEAR: [u8; 4] = [0, 0, 0, 255];
/// Most an 8-bit sRGB channel may move through a decode and encode.
const CHANNEL_TOLERANCE: u8 = 2;

fn block_colour(block: u32) -> [u8; 4] {
    let level = |step: u32| (64 + step * 60) as u8;
    [level(block % 4), level(block / 4 % 4), level(block / 16), 255]
}

/// The block a pixel shows, `None` for the clear colour.
fn decode(pixel: &[u8]) -> Result<Option<u32>, [u8; 4]> {
    let near = |colour: [u8; 4]| {
        pixel
            .iter()
            .zip(colour)
            .all(|(&a, b)| a.abs_diff(b) <= CHANNEL_TOLERANCE)
    };
    if near(CLEAR) {
        return Ok(None);
    }
    (0..64)
        .find(|&block| near(block_colour(block)))
        .map(Some)
        .ok_or([pixel[0], pixel[1], pixel[2], pixel[3]])
}

#[derive(Clone, Copy, Debug)]
struct Layout {
    projection: TilemapProjection,
    /// Cell size in pixels, and in world units at one pixel per unit.
    cell: UVec2,
    stagger_axis: TilemapStaggerAxis,
    stagger_index: TilemapStaggerIndex,
    /// A hexagon's flat side in pixels.
    hex_side: u32,
}

impl Layout {
    const fn new(projection: TilemapProjection, cell: UVec2) -> Self {
        Self {
            projection,
            cell,
            stagger_axis: TilemapStaggerAxis::Y,
            stagger_index: TilemapStaggerIndex::Odd,
            hex_side: 0,
        }
    }

    /// Whether column `x` of a column-staggered layer sits shifted.
    fn shifts_column(self, x: i32) -> bool {
        (x & 1 == 1) != (self.stagger_index == TilemapStaggerIndex::Even)
    }
}

const ORTHOGONAL: Layout = Layout::new(TilemapProjection::Orthogonal, UVec2::new(4, 4));
const ISOMETRIC: Layout = Layout::new(TilemapProjection::Isometric, UVec2::new(4, 2));
/// Every tile draws one whole block, centred on its cell.
const QUAD: Vec2 = Vec2::splat(BLOCK as f32);

/// A cell of a busy pattern: neighbours hold different tiles, some cells are
/// empty and some flipped.
fn pattern(x: i32, y: i32) -> TileCell2D {
    let (x, y) = (x.rem_euclid(1024) as u32, y.rem_euclid(1024) as u32);
    let tile = (x * 7 + y * 13) % STATIC_TILES;
    if (x + 3 * y) % 11 == 0 {
        TileCell2D::EMPTY
    } else if (x * y) % 5 == 1 {
        TileCell2D::transformed(tile, x % 2 == 0, y % 2 == 0, (x + y) % 3 == 0)
    } else {
        TileCell2D::new(tile)
    }
}

fn patterned(bounds: RectInt) -> Vec<TileCell2D> {
    let (min, size) = (bounds.min(), bounds.size());
    (0..size.y)
        .flat_map(|y| (0..size.x).map(move |x| pattern(min.x + x, min.y + y)))
        .collect()
}

/// A quad the CPU packed, in world units, its tile and its tint palette
/// index.
struct Quad {
    min: Vec2,
    max: Vec2,
    tile: u32,
    tint: u8,
}

/// The occupied cells of `range` in the order the CPU packed them, placed as
/// the shader places them. The tilemap sits at the world origin.
fn cpu_packed_quads(
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    layout: Layout,
    origin: Vec2,
    range: TileRange,
) -> Vec<Quad> {
    let width = tilemap.cell_bounds().size().x as u32;
    let min = tilemap.cell_bounds().min();
    let mut cells: Vec<(u32, u32)> = (range.min_y..range.max_y)
        .flat_map(|gy| (range.min_x..range.max_x).map(move |gx| (gx, gy)))
        .collect();
    let staggered = matches!(
        layout.projection,
        TilemapProjection::Staggered | TilemapProjection::Hexagonal
    );
    if layout.projection == TilemapProjection::Isometric {
        cells.sort_by_key(|&(gx, gy)| (gx + gy, gy, gx));
    } else if staggered && layout.stagger_axis == TilemapStaggerAxis::X {
        cells.sort_by_key(|&(gx, gy)| (gy, layout.shifts_column(min.x + gx as i32), gx));
    }
    let cell = layout.cell.as_vec2();
    cells
        .into_iter()
        .filter_map(|(gx, gy)| {
            let value = tilemap.tiles()[(gy * width + gx) as usize];
            let tile = value.tile_id()?;
            let (x, y) = (gx as f32, gy as f32);
            let centre = match layout.projection {
                TilemapProjection::Orthogonal => origin + (Vec2::new(x, y) + 0.5) * cell,
                TilemapProjection::Isometric => origin + Vec2::new(x - y, -(x + y)) * cell * 0.5,
                _ if staggered => {
                    let at = min.to_glam() + IVec2::new(gx as i32, gy as i32);
                    tilemap.tile_to_local(at.to_script(), tileset, 1.0).to_glam()
                }
                other => panic!("no reference cell centre for {other:?}"),
            };
            Some(Quad {
                min: centre - QUAD * 0.5,
                max: centre + QUAD * 0.5,
                tile,
                tint: value.tint(),
            })
        })
        .collect()
}

struct Scene {
    app: App,
    gpu: GpuDevice,
    layout: Layout,
    tileset: Handle<Tileset2D>,
    output: GpuTextureId,
    camera: Entity,
    tilemap: Entity,
}

/// Spawn a patterned tilemap of `layout` over `bounds` at the world origin.
fn spawn_tilemap(app: &mut App, tileset: &Handle<Tileset2D>, layout: Layout, bounds: RectInt) -> Entity {
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset.clone())
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(bounds, patterned(bounds)).unwrap())
        .with_projection(layout.projection)
        .with_stagger_axis(layout.stagger_axis)
        .with_stagger_index(layout.stagger_index)
        .with_hex_side_length(layout.hex_side);
    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, WorldTransform2D::default());
    entity
}

impl Scene {
    fn new(gpu: &GpuDevice, layout: Layout, bounds: RectInt) -> Self {
        let mut app = render2d_app(gpu, RENDER2D_REGISTRIES, AcaciaRenderer::new());
        // Only the test moves the clock animated tiles read.
        app.add_resource(acacia_app::engine::TimeState::new().into_time());
        let atlas = block_atlas(&mut app, gpu);
        let mut tiles: Vec<TileDef2D> = (0..STATIC_TILES).map(block_tile).collect();
        let mut animated = block_tile(ANIMATED_BLOCK);
        animated.animation = vec![
            TileAnimationFrame {
                tile_id: 1,
                duration_secs: 0.5,
            },
            TileAnimationFrame {
                tile_id: 2,
                duration_secs: 0.5,
            },
        ];
        tiles.push(animated);
        let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
            atlas,
            layout.cell,
            tiles,
        ));
        let output = texture(
            gpu,
            &mut app.world.resource_mut::<TextureStore>(),
            TextureFormat::Rgba8UnormSrgb,
        );
        let camera = app.world.spawn();
        app.world.add_component(camera, Camera2D::default());
        app.world.add_component(camera, WorldTransform2D::default());
        app.world.register_component::<Tilemap2D>("Tilemap2D");
        let tilemap = spawn_tilemap(&mut app, &tileset, layout, bounds);
        Self {
            app,
            gpu: gpu.clone(),
            layout,
            tileset,
            output,
            camera,
            tilemap,
        }
    }

    /// Swap the tilemap for a new patterned one over `bounds`.
    fn replace(&mut self, bounds: RectInt) {
        assert!(self.app.world.despawn(self.tilemap));
        self.tilemap = spawn_tilemap(&mut self.app, &self.tileset, self.layout, bounds);
    }

    fn edit(&mut self, edits: &[(IVec2, TileCell2D)]) {
        let mut tilemap = self.app.world.get_component_mut::<Tilemap2D>(self.tilemap).unwrap();
        for &(cell, value) in edits {
            tilemap.set_tile(cell.to_script(), value).unwrap();
        }
    }

    fn render(&mut self, camera: Vec2) -> Vec<u8> {
        let mut wt = self
            .app
            .world
            .get_component_mut::<WorldTransform2D>(self.camera)
            .unwrap();
        *wt = acacia_ecs::engine::world_transform_2d(camera, wt.rotation(), wt.scale().to_glam());
        self.app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            self.output,
            SIZE,
            SIZE,
            TextureFormat::Rgba8UnormSrgb,
        ));
        self.app.run_frame(FrameExecution::RenderOnly);
        let mut graph = RhiRenderGraph::new(SIZE, SIZE);
        graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, self.output);
        acacia_render::engine::run_feature_passes(&AcaciaSpritesFeature::default(), &mut graph, &self.app.world);
        graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
        let mut textures = self.app.world.remove_resource::<TextureStore>().unwrap();
        graph
            .execute_with_world(
                &self.gpu,
                &mut acacia_gpu::TexturePool::new(),
                &mut acacia_gpu::BufferPool::new(),
                &mut textures,
                &mut acacia_gpu::BufferStore::new(),
                &acacia_gpu::PipelineCache::new(),
                &acacia_gpu::BindGroupStore::new(),
                &acacia_gpu::SamplerCache::new(),
                &self.app.world,
            )
            .expect("submit the tilemap painter pass");
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &self.gpu,
            textures.texture(self.output).unwrap(),
            SIZE,
            SIZE,
        ));
        self.app.world.insert_resource(textures);
        pixels
    }

    /// Render from `camera` and hold every pixel to the CPU-packed order,
    /// with `shown` giving the block each tile draws.
    fn check(&mut self, label: &str, camera: Vec2, shown: impl Fn(u32) -> u32) {
        let pixels = self.render(camera);
        let frame = self.app.world.resource::<TilemapPreparedFrame>();
        assert_eq!(frame.tilemaps.len(), 1, "{label}: one prepared tilemap");
        let info = frame.tilemaps[0].info;
        let tilemap = self.app.world.get_component::<Tilemap2D>(self.tilemap).unwrap();
        let tileset = self.tileset.get().expect("the tileset is loaded");
        let quads = cpu_packed_quads(&tilemap, &tileset, self.layout, info.origin.into(), info.range());
        let (mut drawn, mut contested) = (0, 0);
        let mut mismatches = Vec::new();
        for py in 0..SIZE {
            for px in 0..SIZE {
                let point =
                    camera + Vec2::new(px as f32 + 0.5 - (SIZE / 2) as f32, (SIZE / 2) as f32 - py as f32 - 0.5);
                let mut covering = quads
                    .iter()
                    .filter(|quad| quad.min.cmple(point).all() && point.cmplt(quad.max).all());
                let expected = covering.next_back().map(|quad| shown(quad.tile));
                if covering.any(|quad| Some(shown(quad.tile)) != expected) {
                    contested += 1;
                }
                drawn += usize::from(expected.is_some());
                let start = ((py * SIZE + px) * 4) as usize;
                let actual = decode(&pixels[start..start + 4]);
                if actual != Ok(expected) {
                    mismatches.push((px, py, expected, actual));
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "{label}: {} of {} pixels differ from the CPU-packed order, first {:?}",
            mismatches.len(),
            SIZE * SIZE,
            &mismatches[..mismatches.len().min(8)]
        );
        assert!(drawn > 0, "{label}: the view must show tiles");
        assert!(contested > 0, "{label}: the draw order must decide some pixels");
    }
}

fn block_tile(block: u32) -> TileDef2D {
    let min = Vec2::new((block % 8 * BLOCK) as f32, (block / 8 * BLOCK) as f32);
    TileDef2D::from_rect(Rect::from_min_max(min.to_script(), (min + QUAD).to_script()))
}

/// A 64x64 sRGB atlas of 8x8 solid blocks, block `k` at column `k % 8`, row
/// `k / 8`.
fn block_atlas(app: &mut App, gpu: &GpuDevice) -> Handle<TextureAtlas> {
    let mut textures = app.world.resource_mut::<TextureStore>();
    let atlas = texture(gpu, &mut textures, TextureFormat::Rgba8UnormSrgb);
    let texels: Vec<u8> = (0..SIZE)
        .flat_map(|y| (0..SIZE).flat_map(move |x| block_colour(y / BLOCK * 8 + x / BLOCK)))
        .collect();
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(atlas).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &texels,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(atlas),
            width: SIZE,
            height: SIZE,
            ..Default::default()
        },
    ))
}

fn static_tiles(tile: u32) -> u32 {
    tile
}

#[test]
fn orthogonal_cells_match_the_cpu_order_across_a_chunk_edge_pan_and_edits() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Local cell 64, the first of the second 64-cell chunk, starts at world
    // x = (-3 + 64) * 4 = 244 and y = (-5 + 64) * 4 = 236.
    let mut scene = Scene::new(
        &gpu,
        ORTHOGONAL,
        RectInt::new(Vector2Int::new(-3, -5), IVec2::splat(72).to_script()),
    );
    for step in 0..6 {
        let camera = Vec2::new(226.0, 220.0) + Vec2::splat(7.0 * step as f32);
        scene.check(&format!("pan {step}"), camera, static_tiles);
    }

    // Edits in visible rows, one far outside the view, while the map shows.
    let camera = Vec2::new(244.0, 236.0);
    scene.edit(&[
        (IVec2::new(60, 58), TileCell2D::new(3)),
        (IVec2::new(61, 58), TileCell2D::EMPTY),
        (IVec2::new(59, 60), TileCell2D::transformed(9, true, true, false)),
        (IVec2::new(62, 61), TileCell2D::new(40)),
        (IVec2::new(0, -5), TileCell2D::new(5)),
    ]);
    scene.check("row edits", camera, static_tiles);

    // Growing the bounds restrides every row of the grid.
    scene.edit(&[(IVec2::new(71, 59), TileCell2D::new(11))]);
    scene.check("grown bounds", camera, static_tiles);
}

#[test]
fn isometric_cells_match_the_cpu_order_across_a_chunk_edge_pan_and_edits() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu, ISOMETRIC, RectInt::new(Vector2Int::ZERO, Vector2Int::new(72, 70)));
    // Along row 30 across local column 64, centred on each cell in turn.
    let centre = |gx: i32, gy: i32| Vec2::new(((gx - gy) * 2) as f32, -(gx + gy) as f32);
    for gx in [58, 61, 63, 64, 66, 70] {
        scene.check(&format!("pan to column {gx}"), centre(gx, 30), static_tiles);
    }

    let camera = centre(64, 30);
    scene.edit(&[
        (IVec2::new(64, 30), TileCell2D::new(3)),
        (IVec2::new(63, 30), TileCell2D::EMPTY),
        (IVec2::new(64, 29), TileCell2D::transformed(9, false, true, true)),
        (IVec2::new(66, 33), TileCell2D::new(40)),
        (IVec2::new(1, 69), TileCell2D::new(5)),
    ]);
    scene.check("row edits", camera, static_tiles);
}

#[test]
fn isometric_order_matches_for_every_range_shape() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu, ISOMETRIC, RectInt::new(Vector2Int::ZERO, Vector2Int::ONE));
    // Square, wide, tall and single-line ranges, all on screen.
    for (width, height) in [(1, 7), (7, 1), (2, 3), (3, 2), (5, 5), (9, 4), (4, 9), (13, 2), (2, 13)] {
        scene.replace(RectInt::new(Vector2Int::ZERO, Vector2Int::new(width, height)));
        // The middle of the cell centres, kept on whole units so no pixel
        // centre lies on a quad edge.
        let camera = Vec2::new((width - height) as f32, (2 - width - height).div_euclid(2) as f32);
        let label = format!("{width}x{height}");
        scene.check(&label, camera, static_tiles);
        let frame = scene.app.world.resource::<TilemapPreparedFrame>();
        assert_eq!(
            frame.tilemaps[0].info.range_size,
            [width as u32, height as u32],
            "{label}: the whole map is in range"
        );
    }
}

/// Staggered and hexagonal layouts on both stagger axes and indices. Each
/// cell size and hexagon side keeps every cell centre on whole units.
fn staggered_layouts() -> Vec<Layout> {
    let shapes = [
        (TilemapProjection::Staggered, TilemapStaggerAxis::Y, UVec2::new(4, 2), 0),
        (TilemapProjection::Staggered, TilemapStaggerAxis::X, UVec2::new(2, 4), 0),
        (TilemapProjection::Hexagonal, TilemapStaggerAxis::Y, UVec2::new(4, 4), 2),
        (TilemapProjection::Hexagonal, TilemapStaggerAxis::X, UVec2::new(4, 4), 2),
    ];
    shapes
        .into_iter()
        .flat_map(|(projection, stagger_axis, cell, hex_side)| {
            [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even].map(|stagger_index| Layout {
                projection,
                cell,
                stagger_axis,
                stagger_index,
                hex_side,
            })
        })
        .collect()
}

#[test]
fn staggered_and_hexagonal_cells_match_the_cpu_order_on_both_axes_and_indices() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Bounds from an odd min cell, so the first line's shift flips with the
    // stagger index, and wide enough to cross local column 64.
    let bounds = RectInt::new(Vector2Int::new(-3, -5), Vector2Int::new(72, 70));
    for layout in staggered_layouts() {
        let mut scene = Scene::new(&gpu, layout, bounds);
        let tileset = scene.tileset.get().expect("the tileset is loaded");
        let tilemap = scene
            .app
            .world
            .get_component::<Tilemap2D>(scene.tilemap)
            .unwrap()
            .clone();
        let centre = |cell: IVec2| tilemap.tile_to_local(cell.to_script(), &tileset, 1.0);
        // Along row 25 across local column 64, centred on each cell in turn,
        // so the range's first column takes either parity.
        for gx in [58, 61, 63, 64, 66, 70] {
            let cell = IVec2::new(bounds.min().x + gx, 25);
            scene.check(&format!("{layout:?} at {cell}"), centre(cell).to_glam(), static_tiles);
        }

        let cell = IVec2::new(bounds.min().x + 64, 25);
        scene.edit(&[
            (cell, TileCell2D::new(3)),
            (cell - IVec2::X, TileCell2D::EMPTY),
            (cell - IVec2::Y, TileCell2D::transformed(9, false, true, true)),
            (cell + IVec2::new(2, 3), TileCell2D::new(40)),
            (bounds.min().to_glam(), TileCell2D::new(5)),
        ]);
        scene.check(&format!("{layout:?} row edits"), centre(cell).to_glam(), static_tiles);
    }
}

#[test]
fn animated_cells_draw_their_frame_at_each_clock_time() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let bounds = RectInt::new(Vector2Int::ZERO, IVec2::splat(10).to_script());
    let mut scene = Scene::new(&gpu, ORTHOGONAL, bounds);
    let animated: Vec<(IVec2, TileCell2D)> = (0..10)
        .flat_map(|y| (0..10).map(move |x| IVec2::new(x, y)))
        .filter(|cell| (cell.x + cell.y) % 3 == 0)
        .map(|cell| (cell, TileCell2D::new(ANIMATED)))
        .collect();
    scene.edit(&animated);
    let camera = Vec2::splat(20.0);
    for (advance, frame_tile) in [(0.25, 1), (0.5, 2), (0.5, 1)] {
        acacia_app::engine::TimeState::of_mut(&mut scene.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(advance);
        let total = scene.app.world.resource::<Time>().elapsed_time();
        scene.check(&format!("clock {total}"), camera, |tile| {
            if tile == ANIMATED { frame_tile } else { tile }
        });
    }
}

/// The tile every cell of the tint scene holds.
const TINTED_TILE: u32 = 47;

/// The linear, premultiplied colour the tile draws when tinted by `tint`, a
/// linear colour: the texel times the tint in linear light.
fn tinted_source(tint: glam::Vec4) -> glam::Vec4 {
    let [r, g, b, a] = block_colour(TINTED_TILE);
    let texel = acacia_core::Color32::new(r, g, b, a).to_color().to_linear().to_glam() * tint;
    (texel.truncate() * texel.w).extend(texel.w)
}

/// The colour a pixel shows once `sources`, linear premultiplied colours,
/// draw in order over the clear colour with the tilemap's premultiplied
/// `One, OneMinusSrcAlpha` blend, which an sRGB target applies in linear
/// light.
fn composited(sources: impl IntoIterator<Item = glam::Vec4>) -> [u8; 4] {
    let clear = glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    let linear = sources
        .into_iter()
        .fold(clear, |below, source| source + below * (1.0 - source.w));
    let shown = acacia_core::Color::from_linear(linear.to_script()).to_color32();
    [shown.r, shown.g, shown.b, shown.a]
}

/// Give every cell of `scene`'s tilemap the tinted tile with a palette index
/// from its cell, render from `camera`, and hold every pixel to the tints
/// of the cells the CPU-packed order draws over it.
fn check_tinted_cells(scene: &mut Scene, label: &str, camera: Vec2) {
    use acacia_core::Color;

    // Index 3 lies past the palette's end, so it draws the layer colour alone.
    let palette = [
        Color::WHITE,
        Color::new(1.0, 0.25, 0.25, 1.0),
        Color::new(0.5, 1.0, 1.0, 0.5),
    ];
    let layer = Color::new(0.75, 1.0, 0.5, 1.0);
    {
        let mut tilemap = scene.app.world.get_component_mut::<Tilemap2D>(scene.tilemap).unwrap();
        tilemap.set_tint_palette(&palette).unwrap();
        tilemap.set_color(layer);
        let bounds = tilemap.cell_bounds();
        for y in 0..bounds.size().y {
            for x in 0..bounds.size().x {
                let cell = bounds.min().to_glam() + IVec2::new(x, y);
                let tint = (cell.x + 2 * cell.y).rem_euclid(4) as u8;
                tilemap
                    .set_tile(cell.to_script(), TileCell2D::new(TINTED_TILE).with_tint(tint))
                    .unwrap();
            }
        }
    }
    let sources: Vec<glam::Vec4> = (0..4)
        .map(|index| {
            let tint = palette
                .get(index)
                .map_or(glam::Vec4::ONE, |colour| colour.to_linear().to_glam());
            tinted_source(tint * layer.to_linear().to_glam())
        })
        .collect();

    let pixels = scene.render(camera);
    let frame = scene.app.world.resource::<TilemapPreparedFrame>();
    let info = frame.tilemaps[0].info;
    let tilemap = scene.app.world.get_component::<Tilemap2D>(scene.tilemap).unwrap();
    let tileset = scene.tileset.get().expect("the tileset is loaded");
    let quads = cpu_packed_quads(&tilemap, &tileset, scene.layout, info.origin.into(), info.range());
    let mut tints_seen = [false; 4];
    let mut mismatches = Vec::new();
    for py in 0..SIZE {
        for px in 0..SIZE {
            let point = camera + Vec2::new(px as f32 + 0.5 - (SIZE / 2) as f32, (SIZE / 2) as f32 - py as f32 - 0.5);
            // Each cell draws over the ones packed before it, so a
            // translucent tint shows the cells beneath it.
            let covering: Vec<&Quad> = quads
                .iter()
                .filter(|quad| quad.min.cmple(point).all() && point.cmplt(quad.max).all())
                .collect();
            if let Some(top) = covering.last() {
                tints_seen[usize::from(top.tint)] = true;
            }
            let expected = composited(covering.iter().map(|quad| sources[usize::from(quad.tint)]));
            let start = ((py * SIZE + px) * 4) as usize;
            let actual = &pixels[start..start + 4];
            if actual
                .iter()
                .zip(expected)
                .any(|(&a, b)| a.abs_diff(b) > CHANNEL_TOLERANCE)
            {
                mismatches.push((px, py, expected, [actual[0], actual[1], actual[2], actual[3]]));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{label}: {} of {} pixels differ from their cell's tint, first {:?}",
        mismatches.len(),
        SIZE * SIZE,
        &mismatches[..mismatches.len().min(8)]
    );
    assert_eq!(tints_seen, [true; 4], "{label}: the view shows every tint");
    let alone: Vec<[u8; 4]> = sources.iter().map(|&source| composited([source])).collect();
    assert!(
        alone.windows(2).all(|pair| pair[0] != pair[1]),
        "{label}: every tint draws its own colour: {alone:?}"
    );
}

#[test]
fn tinted_cells_multiply_the_texel_by_their_palette_color_and_the_layer_color() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(
        &gpu,
        ORTHOGONAL,
        RectInt::new(Vector2Int::ZERO, IVec2::splat(10).to_script()),
    );
    check_tinted_cells(&mut scene, "orthogonal", Vec2::splat(20.0));
}

#[test]
fn staggered_and_hexagonal_cells_draw_their_tint_on_both_axes_and_indices() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for layout in staggered_layouts() {
        let mut scene = Scene::new(
            &gpu,
            layout,
            RectInt::new(Vector2Int::ZERO, IVec2::splat(10).to_script()),
        );
        let camera = {
            let tileset = scene.tileset.get().expect("the tileset is loaded");
            let tilemap = scene.app.world.get_component::<Tilemap2D>(scene.tilemap).unwrap();
            tilemap.tile_to_local(IVec2::splat(5).to_script(), &tileset, 1.0)
        };
        check_tinted_cells(&mut scene, &format!("{layout:?}"), camera.to_glam());
    }
}
