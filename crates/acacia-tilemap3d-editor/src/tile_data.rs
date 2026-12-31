use acacia_core::BoundsInt;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::host::route_args::string_arg;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_tilemap3d::{CellOrientation, TileCell3D, TileData3D, TilemapCellLayout};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use glam::IVec3;
use serde::Deserialize;
use serde_json::{Value, json};

/// Maximum cell volume allowed for a single editor 3D box fill (`2048 x 2048`
/// cells). Checked before allocating or iterating chunks.
const MAX_EDITOR_FILL_CELLS: u64 = 4_194_304;

#[derive(Deserialize)]
struct Request {
    bytes: Option<String>,
    operation: Operation,
}

#[derive(Deserialize)]
struct CellEdit3D(i32, i32, i32, i32, u8);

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
    FromSource {
        source: String,
    },
    ToSource,
    Bounds,
    Count,
    Get {
        cell: [i32; 3],
    },
    Set {
        cell: [i32; 3],
        tile: i32,
        orientation: u8,
    },
    SetBatch {
        edits: Vec<CellEdit3D>,
    },
    Fill {
        position: [i32; 3],
        size: [i32; 3],
        tile: i32,
        orientation: u8,
    },
    Cells,
    Resize {
        position: [i32; 3],
        size: [i32; 3],
    },
    Compress,
    AutoTileSet {
        tileset: String,
        seed: u64,
        set: u32,
        terrain: u32,
        cells: Vec<[i32; 3]>,
        cell_layout: String,
        stagger_axis: String,
        stagger_index: String,
    },
    AutoTileErase {
        tileset: String,
        seed: u64,
        set: u32,
        cells: Vec<[i32; 3]>,
        cell_layout: String,
        stagger_axis: String,
        stagger_index: String,
    },
    Raycast {
        origin: [f32; 3],
        direction: [f32; 3],
        cell_size: [f32; 3],
        distance: Option<f32>,
    },
}

pub(crate) fn answer(
    project_path: &str,
    _services: Option<&dyn LiveRouteServices>,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let result = string_arg(request, "request").and_then(|text| {
        execute(project_path, &text)
            .map_err(|error| EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error))
    });
    match result {
        Ok(value) => EditorHostResponse::success(Some(value.to_string().into())),
        Err(response) => response,
    }
}

fn execute(project_path: &str, text: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut data = match &request.operation {
        Operation::FromSource { source } => TileData3D::from_source(source).map_err(|error| error.to_string())?,
        _ => match request.bytes {
            Some(bytes) => acacia_tilemap3d::engine::tile_data_3d_from_bytes(
                &BASE64.decode(bytes).map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string())?,
            None if matches!(&request.operation, Operation::New) => TileData3D::new(),
            None => return Err("TileData3D operations require encoded bytes".into()),
        },
    };
    let result = match request.operation {
        Operation::New | Operation::Decode | Operation::FromSource { .. } => None,
        Operation::ToSource => Some(json!(data.to_source().map_err(|error| error.to_string())?)),
        Operation::Bounds => {
            let area = data.cell_bounds();
            Some(json!({"position": area.position().to_array(), "size": area.size().to_array()}))
        }
        Operation::Count => Some(json!(data.used_cell_count())),
        Operation::Get { cell } => Some(cell_value(data.get_tile(cell.into()))?),
        Operation::Set {
            cell,
            tile,
            orientation,
        } => {
            data.set_tile(cell.into(), tile_value(tile, orientation)?)
                .map_err(|error| error.to_string())?;
            None
        }
        Operation::SetBatch { edits } => {
            let mut decoded = Vec::with_capacity(edits.len());
            for CellEdit3D(x, y, z, tile, orientation) in edits {
                decoded.push(([x, y, z], tile_value(tile, orientation)?));
            }
            for (cell, value) in decoded {
                data.set_tile(cell.into(), value).map_err(|error| error.to_string())?;
            }
            None
        }
        Operation::Fill {
            position,
            size,
            tile,
            orientation,
        } => {
            let area = bounds(position, size)?;
            let value = tile_value(tile, orientation)?;
            let affected = if value.is_empty() {
                area.intersect(data.cell_bounds())
            } else {
                area
            };
            ensure_fill_within_limit(affected)?;
            data.box_fill(area, value).map_err(|error| error.to_string())?;
            None
        }
        Operation::Cells => Some(json!(
            data.get_used_cells()
                .map(|(cell, _)| cell.to_array())
                .collect::<Vec<_>>()
        )),
        Operation::Resize { position, size } => {
            data.resize_bounds(bounds(position, size)?);
            None
        }
        Operation::Compress => {
            data.compress_bounds();
            None
        }
        Operation::AutoTileSet {
            tileset,
            seed,
            set,
            terrain,
            cells,
            cell_layout,
            stagger_axis,
            stagger_index,
        } => {
            let layout = parse_cell_layout(&cell_layout)?;
            let stagger = acacia_tilemap3d::engine::stagger_3d_from_names(&stagger_axis, &stagger_index)?;
            let loaded = crate::tileset_tiles::load_tileset(project_path, &tileset, &mut |_| {})?;
            let coords: Vec<IVec3> = cells.into_iter().map(IVec3::from).collect();
            acacia_tilemap3d::engine::apply_auto_tiles_3d(
                &mut data, layout, stagger, &loaded, seed, set, terrain, &coords,
            )
            .map_err(|error| error.to_string())?;
            None
        }
        Operation::AutoTileErase {
            tileset,
            seed,
            set,
            cells,
            cell_layout,
            stagger_axis,
            stagger_index,
        } => {
            let layout = parse_cell_layout(&cell_layout)?;
            let stagger = acacia_tilemap3d::engine::stagger_3d_from_names(&stagger_axis, &stagger_index)?;
            let loaded = crate::tileset_tiles::load_tileset(project_path, &tileset, &mut |_| {})?;
            let coords: Vec<IVec3> = cells.into_iter().map(IVec3::from).collect();
            acacia_tilemap3d::engine::erase_auto_tiles_3d(&mut data, layout, stagger, &loaded, seed, set, &coords)
                .map_err(|error| error.to_string())?;
            None
        }
        Operation::Raycast {
            origin,
            direction,
            cell_size,
            distance,
        } => {
            if origin
                .into_iter()
                .chain(direction)
                .chain(cell_size)
                .any(|v| !v.is_finite())
                || distance.is_some_and(|v| !v.is_finite() || v < 0.0)
            {
                return Err("Ray inputs must be finite and distance nonnegative".into());
            }
            Some(
                match data.raycast(
                    origin.into(),
                    direction.into(),
                    cell_size.into(),
                    distance.unwrap_or(f32::INFINITY),
                ) {
                    Some(hit) => json!({
                        "cell": hit.cell.to_array(), "normal": hit.normal.to_array(),
                        "distance": hit.distance, "value": cell_value(hit.value)?,
                    }),
                    None => Value::Null,
                },
            )
        }
    };
    match result {
        Some(result) => Ok(result),
        None => {
            let bytes = acacia_tilemap3d::engine::tile_data_3d_to_bytes(&data).map_err(|error| error.to_string())?;
            Ok(json!(BASE64.encode(bytes)))
        }
    }
}

fn parse_cell_layout(value: &str) -> Result<TilemapCellLayout, String> {
    match value {
        "Square" => Ok(TilemapCellLayout::Square),
        "Hexagonal" => Ok(TilemapCellLayout::Hexagonal),
        other => Err(format!(
            "Invalid cell layout '{other}': expected 'Square' or 'Hexagonal'"
        )),
    }
}

fn bounds(position: [i32; 3], size: [i32; 3]) -> Result<BoundsInt, String> {
    BoundsInt::try_new(position.into(), size.into()).ok_or_else(|| "Cell bounds are not representable".into())
}

fn ensure_fill_within_limit(area: BoundsInt) -> Result<(), String> {
    let size = area.size();
    let cells = u128::try_from(size.x).ok().and_then(|x| {
        u128::try_from(size.y)
            .ok()
            .and_then(|y| u128::try_from(size.z).ok().map(|z| x * y * z))
    });
    match cells {
        Some(count) if count <= u128::from(MAX_EDITOR_FILL_CELLS) => Ok(()),
        Some(count) => Err(format!(
            "Box fill of {}x{}x{} ({count} cells) exceeds the {MAX_EDITOR_FILL_CELLS}-cell editor limit",
            size.x, size.y, size.z
        )),
        None => Err(format!(
            "Box fill bounds {}x{}x{} exceed the {MAX_EDITOR_FILL_CELLS}-cell editor limit",
            size.x, size.y, size.z
        )),
    }
}

fn tile_value(tile: i32, orientation: u8) -> Result<TileCell3D, String> {
    let orientation = CellOrientation::new(orientation).ok_or("Invalid cell orientation")?;
    match tile {
        -1 => Ok(TileCell3D::EMPTY),
        0.. => Ok(TileCell3D::new(tile as u32, orientation)),
        _ => Err("Tile ids must be nonnegative or -1".into()),
    }
}

fn cell_value(cell: TileCell3D) -> Result<Value, String> {
    let tile = cell
        .tile_id()
        .map(i32::try_from)
        .transpose()
        .map_err(|_| "Tile id exceeds the managed range")?
        .unwrap_or(-1);
    Ok(json!({"tile": tile, "orientation": cell.orientation().index()}))
}
