use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{RectInt, Vector2Int};
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::host::route_args::string_arg;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_render2d::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};
use acacia_tilemap::{TileCell2D, TileData2D};
use acacia_tilemap_core::engine::{GridKind, GridLayout, Stagger};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use glam::{IVec2, UVec2, Vec2};
use serde::Deserialize;
use serde_json::{Value, json};

const FLIP_HORIZONTAL_BIT: u8 = 1;
const FLIP_VERTICAL_BIT: u8 = 1 << 1;
const FLIP_DIAGONAL_BIT: u8 = 1 << 2;
const MAX_FLIP_BITS: u8 = FLIP_HORIZONTAL_BIT | FLIP_VERTICAL_BIT | FLIP_DIAGONAL_BIT;
const MAX_DETAILED_PREVIEW_CELLS: usize = 64;
/// Maximum dense cell count allowed when editor operations grow `TileData2D`
/// (`2048 x 2048` cells, ~32 MiB raw). Checked before allocating.
const MAX_EDITOR_TILE_DATA_CELLS: u64 = 4_194_304;

#[derive(Deserialize)]
struct Request {
    bytes: Option<String>,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GridParams {
    tile_size: [u32; 2],
    projection: String,
    stagger_axis: String,
    stagger_index: String,
    hex_side_length: u32,
}

#[derive(Deserialize)]
struct CellEdit2D(i32, i32, i32, u8, u8);

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    New,
    Decode,
    Bounds,
    Get {
        cell: [i32; 2],
    },
    Set {
        cell: [i32; 2],
        tile: i32,
        flips: u8,
        tint: u8,
    },
    SetBatch {
        edits: Vec<CellEdit2D>,
    },
    Fill {
        position: [i32; 2],
        size: [i32; 2],
        tile: i32,
        flips: u8,
        tint: u8,
    },
    Resize {
        position: [i32; 2],
        size: [i32; 2],
    },
    Compress,
    AutoTileSet {
        tileset: String,
        seed: u64,
        set: u32,
        terrain: u32,
        cells: Vec<[i32; 2]>,
        projection: String,
        stagger_axis: String,
        stagger_index: String,
    },
    AutoTileErase {
        tileset: String,
        seed: u64,
        set: u32,
        cells: Vec<[i32; 2]>,
        projection: String,
        stagger_axis: String,
        stagger_index: String,
    },
    CellAt {
        local: [f32; 2],
        #[serde(flatten)]
        grid: GridParams,
    },
    CellOutline {
        cell: [i32; 2],
        #[serde(flatten)]
        grid: GridParams,
    },
    CellsPreview {
        cells: Vec<[i32; 2]>,
        #[serde(flatten)]
        grid: GridParams,
    },
    BoxPreview {
        position: [i32; 2],
        size: [i32; 2],
        #[serde(flatten)]
        grid: GridParams,
    },
}

pub(crate) fn answer(
    project_path: &str,
    services: Option<&dyn LiveRouteServices>,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let result = string_arg(request, "request").and_then(|text| {
        execute(project_path, services, &text)
            .map_err(|error| EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error))
    });
    match result {
        Ok(value) => EditorHostResponse::success(Some(value.to_string().into())),
        Err(response) => response,
    }
}

fn execute(project_path: &str, services: Option<&dyn LiveRouteServices>, text: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(text).map_err(|error| error.to_string())?;
    match request.operation {
        Operation::CellAt { local, grid } => {
            if !local[0].is_finite() || !local[1].is_finite() {
                return Err("Cell query coordinates must be finite".into());
            }
            let layout = grid_layout(&grid, world_pixels_per_unit(services))?;
            Ok(json!(layout.cell_at(Vec2::from(local)).to_array()))
        }
        Operation::CellOutline { cell, grid } => {
            let layout = grid_layout(&grid, world_pixels_per_unit(services))?;
            Ok(json!(outline_array(&layout, IVec2::from(cell))))
        }
        Operation::CellsPreview { cells, grid } => {
            let layout = grid_layout(&grid, world_pixels_per_unit(services))?;
            let polygons = if cells.len() <= MAX_DETAILED_PREVIEW_CELLS {
                cells
                    .into_iter()
                    .map(|cell| outline_array(&layout, IVec2::from(cell)))
                    .collect::<Vec<_>>()
            } else {
                vec![bounding_polygon_for_cells(&layout, &cells)]
            };
            Ok(json!({ "polygons": polygons }))
        }
        Operation::BoxPreview { position, size, grid } => {
            let layout = grid_layout(&grid, world_pixels_per_unit(services))?;
            let area = rect(position, size)?;
            let polygons = if area.is_empty() {
                Vec::new()
            } else if area.cell_count() <= MAX_DETAILED_PREVIEW_CELLS {
                area.cells()
                    .map(|cell| outline_array(&layout, cell.to_glam()))
                    .collect::<Vec<_>>()
            } else {
                vec![bounding_polygon_for_rect(&layout, area)]
            };
            Ok(json!({ "polygons": polygons }))
        }
        operation => execute_tile_data(project_path, request.bytes, operation),
    }
}

fn world_pixels_per_unit(services: Option<&dyn LiveRouteServices>) -> f32 {
    let mut ppu = None;
    if let Some(services) = services {
        services.with_viewport_world(&mut |world| {
            ppu = world.get_resource::<PixelsPerUnit>().map(|ppu| *ppu);
        });
    }
    let ppu = ppu.unwrap_or_default().0;
    if ppu.is_finite() && ppu > 0.0 {
        ppu
    } else {
        DEFAULT_PIXELS_PER_UNIT
    }
}

fn execute_tile_data(project_path: &str, bytes: Option<String>, operation: Operation) -> Result<Value, String> {
    let mut data = match bytes {
        Some(encoded) => acacia_tilemap::engine::tilemap2d::tile_data_2d_from_bytes(
            &BASE64.decode(encoded).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?,
        None if matches!(operation, Operation::New) => TileData2D::default(),
        None => return Err("TileData2D operations require encoded bytes".into()),
    };
    let result = match operation {
        Operation::New | Operation::Decode => None,
        Operation::Bounds => {
            let area = data.cell_bounds();
            Some(json!({"position": area.min().to_array(), "size": area.size().to_array()}))
        }
        Operation::Get { cell } => Some(cell_value(data.get_tile(IVec2::from(cell).to_script()))?),
        Operation::Set {
            cell,
            tile,
            flips,
            tint,
        } => {
            let cell = IVec2::from(cell);
            let value = tile_value(tile, flips, tint)?;
            let current = data.cell_bounds();
            let next = if value.is_empty() {
                current
            } else {
                current.encapsulate(cell.to_script()).ok_or_else(bounds_limit_error)?
            };
            ensure_bounds_growth_within_limit(current, next)?;
            data.set_tile(cell.to_script(), value)
                .map_err(|error| error.to_string())?;
            None
        }
        Operation::SetBatch { edits } => {
            apply_batch(&mut data, edits)?;
            None
        }
        Operation::Fill {
            position,
            size,
            tile,
            flips,
            tint,
        } => {
            let area = rect(position, size)?;
            let value = tile_value(tile, flips, tint)?;
            fill_rect(&mut data, area, value)?;
            None
        }
        Operation::Resize { position, size } => {
            let area = rect(position, size)?;
            ensure_bounds_growth_within_limit(data.cell_bounds(), area)?;
            data.resize_bounds(area).map_err(|error| error.to_string())?;
            None
        }
        Operation::Compress => {
            data.compress_bounds().map_err(|error| error.to_string())?;
            None
        }
        Operation::AutoTileSet {
            tileset,
            seed,
            set,
            terrain,
            cells,
            projection,
            stagger_axis,
            stagger_index,
        } => {
            let kind = grid_kind(&projection, &stagger_axis, &stagger_index)?;
            let (_, _, loaded) = crate::tileset_tiles::load_tileset(project_path, &tileset, &mut |_| {})?;
            let coords: Vec<IVec2> = cells.into_iter().map(IVec2::from).collect();
            let current = data.cell_bounds();
            let mut grown = current;
            for &cell in &coords {
                grown = grown.encapsulate(cell.to_script()).ok_or_else(bounds_limit_error)?;
            }
            ensure_bounds_growth_within_limit(current, grown)?;
            acacia_tilemap::engine::tilemap2d::apply_auto_tiles_2d(
                &mut data, kind, &loaded, seed, set, terrain, &coords,
            )
            .map_err(|error| error.to_string())?;
            None
        }
        Operation::AutoTileErase {
            tileset,
            seed,
            set,
            cells,
            projection,
            stagger_axis,
            stagger_index,
        } => {
            let kind = grid_kind(&projection, &stagger_axis, &stagger_index)?;
            let (_, _, loaded) = crate::tileset_tiles::load_tileset(project_path, &tileset, &mut |_| {})?;
            let coords: Vec<IVec2> = cells.into_iter().map(IVec2::from).collect();
            acacia_tilemap::engine::tilemap2d::erase_auto_tiles_2d(&mut data, kind, &loaded, seed, set, &coords)
                .map_err(|error| error.to_string())?;
            None
        }
        Operation::CellAt { .. }
        | Operation::CellOutline { .. }
        | Operation::CellsPreview { .. }
        | Operation::BoxPreview { .. } => unreachable!("grid operations handled above"),
    };
    match result {
        Some(value) => Ok(value),
        None => {
            let encoded =
                acacia_tilemap::engine::tilemap2d::tile_data_2d_to_bytes(&data).map_err(|error| error.to_string())?;
            Ok(json!(BASE64.encode(encoded)))
        }
    }
}

fn bounds_limit_error() -> String {
    format!("Tile edit bounds exceed the {MAX_EDITOR_TILE_DATA_CELLS}-cell editor limit")
}

fn bounds_cell_count(bounds: RectInt) -> u64 {
    let size = bounds.size();
    u64::from(u32::try_from(size.x).unwrap_or(0)) * u64::from(u32::try_from(size.y).unwrap_or(0))
}

fn ensure_bounds_growth_within_limit(current: RectInt, next: RectInt) -> Result<(), String> {
    let next_cells = bounds_cell_count(next);
    if next_cells > MAX_EDITOR_TILE_DATA_CELLS && next_cells > bounds_cell_count(current) {
        let size = next.size();
        return Err(format!(
            "Tile edit would grow TileData2D to {}x{} ({next_cells} cells), exceeding the \
             {MAX_EDITOR_TILE_DATA_CELLS}-cell editor limit",
            size.x, size.y
        ));
    }
    Ok(())
}

fn apply_batch(data: &mut TileData2D, edits: Vec<CellEdit2D>) -> Result<(), String> {
    if edits.is_empty() {
        return Ok(());
    }
    let current = data.cell_bounds();
    let mut decoded = Vec::with_capacity(edits.len());
    let mut grown = current;
    for CellEdit2D(x, y, tile, flips, tint) in edits {
        let cell = IVec2::new(x, y);
        let value = tile_value(tile, flips, tint)?;
        if !value.is_empty() {
            grown = grown.encapsulate(cell.to_script()).ok_or_else(bounds_limit_error)?;
        }
        decoded.push((cell, value));
    }
    ensure_bounds_growth_within_limit(current, grown)?;
    data.resize_bounds(grown).map_err(|error| error.to_string())?;
    for (cell, value) in decoded {
        data.set_tile(cell.to_script(), value)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn fill_rect(data: &mut TileData2D, area: RectInt, value: TileCell2D) -> Result<(), String> {
    if area.is_empty() {
        return Ok(());
    }
    let current = data.cell_bounds();
    if value.is_empty() {
        let overlap = current.intersect(area);
        for cell in overlap.cells() {
            data.set_tile(cell, value).map_err(|error| error.to_string())?;
        }
        return Ok(());
    }
    let last = area.max().to_glam() - IVec2::ONE;
    let grown = current
        .encapsulate(area.min())
        .and_then(|bounds| bounds.encapsulate(last.to_script()))
        .ok_or_else(bounds_limit_error)?;
    ensure_bounds_growth_within_limit(current, grown)?;
    data.resize_bounds(grown).map_err(|error| error.to_string())?;
    for cell in area.cells() {
        data.set_tile(cell, value).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn rect(position: [i32; 2], size: [i32; 2]) -> Result<RectInt, String> {
    RectInt::try_new(IVec2::from(position).to_script(), IVec2::from(size).to_script())
        .ok_or_else(|| "Cell bounds are not representable".into())
}

fn tile_value(tile: i32, flips: u8, tint: u8) -> Result<TileCell2D, String> {
    if flips & !MAX_FLIP_BITS != 0 {
        return Err("Invalid tile flip bits".into());
    }
    match tile {
        -1 => {
            if flips != 0 || tint != 0 {
                return Err("An empty cell cannot carry flips or a tint".into());
            }
            Ok(TileCell2D::EMPTY)
        }
        0.. => Ok(TileCell2D::transformed(
            tile as u32,
            flips & FLIP_HORIZONTAL_BIT != 0,
            flips & FLIP_VERTICAL_BIT != 0,
            flips & FLIP_DIAGONAL_BIT != 0,
        )
        .with_tint(tint)),
        _ => Err("Tile ids must be nonnegative or -1".into()),
    }
}

fn cell_value(cell: TileCell2D) -> Result<Value, String> {
    let tile = cell
        .tile_id()
        .map(i32::try_from)
        .transpose()
        .map_err(|_| "Tile id exceeds the managed range")?
        .unwrap_or(-1);
    let flips = (if cell.flip_horizontal() { FLIP_HORIZONTAL_BIT } else { 0 })
        | (if cell.flip_vertical() { FLIP_VERTICAL_BIT } else { 0 })
        | (if cell.flip_diagonal() { FLIP_DIAGONAL_BIT } else { 0 });
    Ok(json!({ "tile": tile, "flips": flips, "tint": cell.tint() }))
}

fn grid_kind(projection: &str, stagger_axis: &str, stagger_index: &str) -> Result<GridKind, String> {
    let axis = match stagger_axis {
        "X" => TilemapStaggerAxis::X,
        "Y" => TilemapStaggerAxis::Y,
        other => return Err(format!("Invalid stagger axis '{other}': expected 'X' or 'Y'")),
    };
    let index = match stagger_index {
        "Odd" => TilemapStaggerIndex::Odd,
        "Even" => TilemapStaggerIndex::Even,
        other => return Err(format!("Invalid stagger index '{other}': expected 'Odd' or 'Even'")),
    };
    let stagger = Stagger { axis, index };
    match projection {
        "Orthogonal" => Ok(GridKind::Square),
        "Isometric" => Ok(GridKind::Isometric),
        "Staggered" => Ok(GridKind::Staggered(stagger)),
        "Hexagonal" => Ok(GridKind::Hexagonal(stagger)),
        other => Err(format!(
            "Invalid projection '{other}': expected Orthogonal, Isometric, Staggered or Hexagonal"
        )),
    }
}

fn grid_layout(params: &GridParams, pixels_per_unit: f32) -> Result<GridLayout, String> {
    if params.tile_size[0] == 0 || params.tile_size[1] == 0 {
        return Err("Tile size must be positive on both axes".into());
    }
    let kind = grid_kind(&params.projection, &params.stagger_axis, &params.stagger_index)?;
    let size = UVec2::from(params.tile_size).as_vec2() / pixels_per_unit;
    let side = params.hex_side_length as f32 / pixels_per_unit;
    Ok(GridLayout::new(kind, size, side))
}

fn outline_array(layout: &GridLayout, cell: IVec2) -> Vec<[f32; 2]> {
    layout
        .outline(cell)
        .into_iter()
        .map(|corner| corner.to_array())
        .collect()
}

fn bounding_polygon_for_rect(layout: &GridLayout, area: RectInt) -> Vec<[f32; 2]> {
    let min = area.min();
    let max = area.max().to_glam() - IVec2::ONE;
    let mut samples = vec![
        min,
        Vector2Int::new(max.x, min.y),
        Vector2Int::new(min.x, max.y),
        max.to_script(),
    ];
    if let Some(stagger) = layout.stagger() {
        match stagger.axis {
            TilemapStaggerAxis::Y if max.y > min.y => {
                samples.push(Vector2Int::new(min.x, min.y + 1));
                samples.push(Vector2Int::new(max.x, min.y + 1));
                samples.push(Vector2Int::new(min.x, max.y - 1));
                samples.push(Vector2Int::new(max.x, max.y - 1));
            }
            TilemapStaggerAxis::X if max.x > min.x => {
                samples.push(Vector2Int::new(min.x + 1, min.y));
                samples.push(Vector2Int::new(min.x + 1, max.y));
                samples.push(Vector2Int::new(max.x - 1, min.y));
                samples.push(Vector2Int::new(max.x - 1, max.y));
            }
            _ => {}
        }
    }
    polygon_aabb(layout, samples.into_iter().map(|cell| cell.to_glam()))
}

fn bounding_polygon_for_cells(layout: &GridLayout, cells: &[[i32; 2]]) -> Vec<[f32; 2]> {
    let Some(first) = cells.first().copied() else {
        return Vec::new();
    };
    let mut min = IVec2::from(first);
    let mut max = min;
    for &cell in &cells[1..] {
        let cell = IVec2::from(cell);
        min = min.min(cell);
        max = max.max(cell);
    }
    if let Some(area) = RectInt::try_from_min_max(min.to_script(), max.saturating_add(IVec2::ONE).to_script()) {
        return bounding_polygon_for_rect(layout, area);
    }
    polygon_aabb(
        layout,
        [min, IVec2::new(max.x, min.y), IVec2::new(min.x, max.y), max].into_iter(),
    )
}

fn polygon_aabb(layout: &GridLayout, cells: impl Iterator<Item = IVec2>) -> Vec<[f32; 2]> {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for cell in cells {
        for corner in layout.outline(cell) {
            min = min.min(corner);
            max = max.max(corner);
        }
    }
    vec![[min.x, min.y], [max.x, min.y], [max.x, max.y], [min.x, max.y]]
}

#[cfg(test)]
#[path = "tests/tile_data.rs"]
mod tests;
