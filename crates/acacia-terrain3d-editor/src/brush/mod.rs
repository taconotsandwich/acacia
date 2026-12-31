//! Atomic multi-tile 3D terrain brush editing routed through `EditorSession`.
//!
//! Converts world-space brush arguments through the target `Terrain3D` node's
//! full 3D world transform chain and `WorldOriginXZ` offset once in Rust,
//! resolves the node's `TerrainData` asset and listed `.terrain-tile` files
//! through the project's import store, applies the brush with seamless
//! cross-border heights and baked normals, and commits every modified tile in
//! one journaled `AssetFilesystemOperation`.

mod frame;
mod loader;
mod ops;
mod query;

pub(crate) use query::{TerrainQuery, query_terrain};

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acacia_asset::ProjectImportStore;
use acacia_core::AssetId;
use acacia_editor::project::{
    EditorProjectError, RewriteProjectAssetFile, open_project_dir_from_state, rewrite_project_assets_journaled,
};
use acacia_editor::project_capabilities::editor_package_capabilities_for_project;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_terrain::engine::terrain3d::{
    terrain_data_height_range, terrain_data_heightmap_format, terrain_data_heightmap_resolution, terrain_data_layers,
    terrain_data_splatmap_resolution, terrain_data_tile_world_size, terrain_data_tiles, terrain_tile_data_heightmap,
};
use acacia_terrain::tile_loader::derived::{NeighborHeightmaps, rebuild_derived_tile_data_with_neighbors};
use acacia_terrain::tile_loader::payload::encode_tile;
use acacia_terrain::{MAX_LAYERS, TerrainData, TerrainTileData};
use glam::Vec3;

use self::frame::{TerrainBrushFrame, read_terrain_component};
use self::loader::{load_listed_tile, load_terrain_data};
use self::ops::{EdgeTouches, apply_operation_to_loaded, find_touched_tiles};

/// Error message returned on every path when a 3D terrain edit is attempted
/// while Play is active.
pub const PLAY_REFUSAL_MESSAGE: &str = "3D terrain editing is refused while Play is active. Stop Play first.";

const BRUSH_REFRESH_HINTS: [EditorRefreshHint; 5] = [
    EditorRefreshHint::World,
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

/// Validated brush operation carried by `Acacia.Editor.Session.Terrain3D.ApplyBrush`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrushOperation {
    SetHeight {
        height: f32,
    },
    AddHeight {
        delta: f32,
        falloff: f32,
    },
    Smooth {
        strength: f32,
        falloff: f32,
    },
    Flatten {
        target_height: f32,
        strength: f32,
        falloff: f32,
    },
    Paint {
        layer_index: usize,
        strength: f32,
        falloff: f32,
    },
    SetHole {
        is_hole: bool,
    },
}

impl BrushOperation {
    fn is_height_edit(self) -> bool {
        matches!(
            self,
            Self::SetHeight { .. } | Self::AddHeight { .. } | Self::Smooth { .. } | Self::Flatten { .. }
        )
    }

    fn default_label(self) -> &'static str {
        match self {
            Self::SetHeight { .. } => "Set terrain height",
            Self::AddHeight { .. } => "Add terrain height",
            Self::Smooth { .. } => "Smooth terrain",
            Self::Flatten { .. } => "Flatten terrain",
            Self::Paint { .. } => "Paint terrain",
            Self::SetHole { is_hole: true } => "Set terrain hole",
            Self::SetHole { is_hole: false } => "Clear terrain hole",
        }
    }
}

/// Complete validated brush edit request targeting one 3D terrain node.
#[derive(Clone, Debug, PartialEq)]
pub struct BrushCommand {
    pub node_id: String,
    pub operation: BrushOperation,
    pub position: Vec3,
    pub radius: f32,
    pub label: Option<String>,
}

pub(crate) enum BrushError {
    InvalidArguments(String),
    State(String),
    Project(EditorProjectError),
}

impl From<EditorProjectError> for BrushError {
    fn from(error: EditorProjectError) -> Self {
        Self::Project(error)
    }
}

pub(super) struct LoadedTile {
    pub(super) rel_path: String,
    pub(super) original_bytes: Vec<u8>,
    pub(super) data: TerrainTileData,
}

/// Apply `command` to the target 3D terrain node's authored tile assets in one
/// atomic journaled editor operation.
pub fn apply_brush(session: &mut EditorSession, command: &BrushCommand) -> EditorCommandResult {
    if session.play_session_state().is_active() || session.play_backend_active() {
        return EditorCommandResult::failed(
            PLAY_REFUSAL_MESSAGE,
            "terrain3d",
            EditorCommandErrorKind::State,
            Vec::new(),
        );
    }

    let label = command
        .label
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| command.operation.default_label())
        .to_owned();

    let mut cx = session.edit_context();
    let outcome = cx.project(|service, state| {
        let project_dir = open_project_dir_from_state(state)?;
        if !editor_package_capabilities_for_project(&project_dir).can_create_terrain3d {
            return Err(BrushError::State(
                "3D terrain editing requires the acacia-terrain3d package to be enabled in this project.".into(),
            ));
        }
        let (terrain_data_ref, world_origin_xz) = read_terrain_component(state, &command.node_id)?;
        let frame = TerrainBrushFrame::resolve(
            state.expanded_nodes(),
            &command.node_id,
            world_origin_xz,
            command.position,
            command.radius,
        )?;
        let store = ProjectImportStore::open(&project_dir)
            .map_err(|error| BrushError::State(format!("Failed to open project import store: {error}")))?;
        let terrain_data = load_terrain_data(&project_dir, &store, &terrain_data_ref)?;

        let rewrites = compute_tile_rewrites(&project_dir, &store, &terrain_data, &frame, command)?;
        drop(store);

        let operation = rewrite_project_assets_journaled(service, state, &label, rewrites)?;
        Ok::<_, BrushError>((operation, ()))
    });

    cx.commit_with(
        outcome,
        "terrain3d",
        &BRUSH_REFRESH_HINTS,
        |operation, ()| {
            (
                format!("{}.", operation.label),
                format!("{} had no effect.", operation.label),
            )
        },
        |_, ()| {},
        |session, err| match err {
            BrushError::InvalidArguments(message) => {
                session.edit_context().report_error(&message, "terrain3d");
                EditorCommandResult::failed(
                    message,
                    "terrain3d",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
            BrushError::State(message) => {
                session.edit_context().report_error(&message, "terrain3d");
                EditorCommandResult::failed(
                    message,
                    "terrain3d",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
            BrushError::Project(error) => session
                .edit_context()
                .report("Terrain3D edit failed", "terrain3d", error),
        },
    )
    .0
}

fn compute_tile_rewrites(
    project_dir: &Path,
    store: &ProjectImportStore,
    terrain_data: &TerrainData,
    frame: &TerrainBrushFrame,
    command: &BrushCommand,
) -> Result<Vec<RewriteProjectAssetFile>, BrushError> {
    if let BrushOperation::Paint { layer_index, .. } = command.operation {
        let layer_count = terrain_data_layers(terrain_data).len();
        if layer_index >= MAX_LAYERS || layer_index >= layer_count {
            return Err(BrushError::InvalidArguments(format!(
                "layerIndex {layer_index} is out of range for terrain with {layer_count} layers (max {MAX_LAYERS})."
            )));
        }
        let hm_res = terrain_data_heightmap_resolution(terrain_data);
        let splat_res = terrain_data_splatmap_resolution(terrain_data);
        if splat_res != hm_res {
            return Err(BrushError::State(format!(
                "Terrain splatmap resolution {splat_res} does not match tile heightmap resolution {hm_res}."
            )));
        }
    }

    let resolution = terrain_data_heightmap_resolution(terrain_data);
    let tile_world_size = terrain_data_tile_world_size(terrain_data);
    let format = terrain_data_heightmap_format(terrain_data);
    let height_range = terrain_data_height_range(terrain_data);
    let listed_tiles = terrain_data_tiles(terrain_data);

    let touched_coords = find_touched_tiles(listed_tiles, resolution, tile_world_size, frame, command.radius);
    if touched_coords.is_empty() {
        return Err(BrushError::State(format!(
            "Terrain3D brush at ({:.3}, {:.3}, {:.3}) with radius {:.3} touches no authored terrain tiles.",
            command.position.x, command.position.y, command.position.z, command.radius
        )));
    }

    let mut loaded: BTreeMap<[u32; 2], LoadedTile> = BTreeMap::new();
    for &coord in &touched_coords {
        let tile_id = listed_tiles[&coord];
        let tile = load_listed_tile(project_dir, store, terrain_data, coord, tile_id)?;
        loaded.insert(coord, tile);
    }

    if matches!(command.operation, BrushOperation::Smooth { .. }) {
        for neighbor in neighbor_coords(&touched_coords, listed_tiles, true) {
            if let Entry::Vacant(slot) = loaded.entry(neighbor) {
                let tile_id = listed_tiles[&neighbor];
                let tile = load_listed_tile(project_dir, store, terrain_data, neighbor, tile_id)?;
                slot.insert(tile);
            }
        }
    }

    let mut edge_bands: BTreeMap<[u32; 2], EdgeTouches> = BTreeMap::new();
    apply_operation_to_loaded(
        &mut loaded,
        &touched_coords,
        terrain_data,
        frame,
        command,
        &mut edge_bands,
    )?;

    let mut tiles_to_encode: BTreeSet<[u32; 2]> = touched_coords.iter().copied().collect();

    if command.operation.is_height_edit() {
        let normal_dirty = collect_normal_dirty_tiles(&touched_coords, &edge_bands, listed_tiles);
        let mut required_for_normals = normal_dirty.clone();
        for n in neighbor_coords(&normal_dirty, listed_tiles, false) {
            required_for_normals.insert(n);
        }
        for coord in required_for_normals {
            if let Entry::Vacant(slot) = loaded.entry(coord) {
                let tile_id = listed_tiles[&coord];
                let tile = load_listed_tile(project_dir, store, terrain_data, coord, tile_id)?;
                slot.insert(tile);
            }
        }

        let heightmaps: BTreeMap<[u32; 2], Vec<u8>> = loaded
            .iter()
            .map(|(&coord, tile)| (coord, terrain_tile_data_heightmap(&tile.data).to_vec()))
            .collect();

        for &coord in &normal_dirty {
            let neighbors = NeighborHeightmaps {
                left: coord[0]
                    .checked_sub(1)
                    .and_then(|x| heightmaps.get(&[x, coord[1]]).map(Vec::as_slice)),
                right: heightmaps.get(&[coord[0] + 1, coord[1]]).map(Vec::as_slice),
                down: coord[1]
                    .checked_sub(1)
                    .and_then(|y| heightmaps.get(&[coord[0], y]).map(Vec::as_slice)),
                up: heightmaps.get(&[coord[0], coord[1] + 1]).map(Vec::as_slice),
            };
            let tile = loaded.get_mut(&coord).expect("dirty tile was loaded");
            rebuild_derived_tile_data_with_neighbors(&mut tile.data, format, height_range, tile_world_size, neighbors)
                .map_err(|error| {
                    BrushError::State(format!(
                        "Failed to rebuild derived data for terrain tile ({}, {}) '{}': {error}",
                        coord[0], coord[1], tile.rel_path
                    ))
                })?;
            tiles_to_encode.insert(coord);
        }
    }

    let mut rewrites = Vec::with_capacity(tiles_to_encode.len());
    for coord in tiles_to_encode {
        let tile = loaded.get(&coord).expect("encoded tile was loaded");
        let encoded = encode_tile(&tile.data, format).map_err(|error| {
            BrushError::State(format!(
                "Failed to encode terrain tile ({}, {}) '{}': {error}",
                coord[0], coord[1], tile.rel_path
            ))
        })?;
        if encoded != tile.original_bytes {
            rewrites.push(RewriteProjectAssetFile {
                path: tile.rel_path.clone(),
                bytes: encoded,
            });
        }
    }
    Ok(rewrites)
}

fn collect_normal_dirty_tiles(
    touched_coords: &BTreeSet<[u32; 2]>,
    edge_bands: &BTreeMap<[u32; 2], EdgeTouches>,
    listed_tiles: &BTreeMap<[u32; 2], AssetId>,
) -> BTreeSet<[u32; 2]> {
    let mut normal_dirty = touched_coords.clone();
    for (&coord, touches) in edge_bands {
        if touches.left_inner && coord[0] > 0 {
            let n = [coord[0] - 1, coord[1]];
            if listed_tiles.contains_key(&n) {
                normal_dirty.insert(n);
            }
        }
        if touches.right_inner {
            let n = [coord[0] + 1, coord[1]];
            if listed_tiles.contains_key(&n) {
                normal_dirty.insert(n);
            }
        }
        if touches.down_inner && coord[1] > 0 {
            let n = [coord[0], coord[1] - 1];
            if listed_tiles.contains_key(&n) {
                normal_dirty.insert(n);
            }
        }
        if touches.up_inner {
            let n = [coord[0], coord[1] + 1];
            if listed_tiles.contains_key(&n) {
                normal_dirty.insert(n);
            }
        }
    }
    normal_dirty
}

fn neighbor_coords(
    coords: &BTreeSet<[u32; 2]>,
    listed_tiles: &BTreeMap<[u32; 2], AssetId>,
    include_diagonals: bool,
) -> BTreeSet<[u32; 2]> {
    let mut out = BTreeSet::new();
    for &[tx, ty] in coords {
        for dy in -1i64..=1 {
            for dx in -1i64..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                if !include_diagonals && dx != 0 && dy != 0 {
                    continue;
                }
                let nx = tx as i64 + dx;
                let ny = ty as i64 + dy;
                if nx < 0 || ny < 0 {
                    continue;
                }
                let key = [nx as u32, ny as u32];
                if listed_tiles.contains_key(&key) {
                    out.insert(key);
                }
            }
        }
    }
    out
}
