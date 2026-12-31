//! Creation of new 3D terrain assets (`acacia.terrain.terraindata`) and their
//! initial `.terrain-tile` grids in a single undoable journal step.

use std::fmt::Write as _;

use acacia_core::{AssetId, HeightmapFormat};
use acacia_editor::package::{NewAssetProvider, NewAssetTemplateProvider};
use acacia_editor::project::{
    EditorProjectError, NewProjectAssetFile, create_project_assets_journaled, normalize_asset_stem,
    open_project_dir_from_state,
};
use acacia_editor::project_capabilities::editor_package_capabilities_for_project;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_terrain::engine::terrain3d::{TerrainTileDataFields, new_terrain_tile_data};
use acacia_terrain::tile_loader::derived::rebuild_derived_tile_data;
use acacia_terrain::tile_loader::payload::encode_tile;
use acacia_terrain::{HoleMask, TexelRect, TileBlobError, sample_height_nearest, write_heights_region};
use glam::UVec2;

/// Default tile grid dimensions for a newly created 3D terrain (4 x 4 tiles).
pub const DEFAULT_GRID_SIZE: UVec2 = UVec2::new(4, 4);

/// Default world-space width and depth of each tile in meters (256 m total).
pub const DEFAULT_TILE_WORLD_SIZE: f32 = 64.0;

/// Default vertical height range in meters for newly created `r16_unorm` terrains.
pub const DEFAULT_HEIGHT_RANGE: (f32, f32) = (-100.0, 100.0);

/// Default per-tile heightmap vertex resolution (`2^n + 1`).
pub const DEFAULT_HEIGHTMAP_RESOLUTION: u32 = 65;

/// Default per-tile splatmap resolution.
pub const DEFAULT_SPLATMAP_RESOLUTION: u32 = 65;

/// Default heightmap storage format for newly created terrains.
pub const DEFAULT_HEIGHTMAP_FORMAT: HeightmapFormat = HeightmapFormat::R16Unorm;

/// Registers `"terrain3d"` creation in the editor registry.
pub(crate) const NEW_ASSET: NewAssetProvider = NewAssetProvider {
    package: crate::PACKAGE,
    kind: "terrain3d",
    create: create_terrain3d_asset,
    create_route: None,
};

/// Registers `"terrain3d"` template creation for the Asset Browser Create menu.
pub(crate) const NEW_TEMPLATE: NewAssetTemplateProvider = NewAssetTemplateProvider {
    package: crate::PACKAGE,
    kind: "terrain3d",
    folder: "terrains",
    name: |_, _| Some("Terrain3D".to_owned()),
    create: |session, _, name| create_terrain3d_asset(session, name),
};

/// Exact world height decoded from a `DEFAULT_HEIGHTMAP_FORMAT` tile encoded at
/// `target_height` over `DEFAULT_HEIGHT_RANGE`.
///
/// With `r16_unorm` over `-100.0..100.0`, `0.0` falls between two discrete
/// `u16` steps (`32767` and `32768`), so tests compare against this exact
/// quantized value rather than using a loose tolerance.
pub fn exact_stored_height(target_height: f32) -> f32 {
    let resolution = 2;
    let mut heightmap = vec![0u8; (resolution * resolution) as usize * DEFAULT_HEIGHTMAP_FORMAT.bytes_per_texel()];
    let heights = [target_height; 4];
    write_heights_region(
        &mut heightmap,
        DEFAULT_HEIGHTMAP_FORMAT,
        resolution,
        DEFAULT_HEIGHT_RANGE,
        TexelRect::new(0, 0, resolution, resolution),
        &heights,
    );
    sample_height_nearest(
        &heightmap,
        DEFAULT_HEIGHTMAP_FORMAT,
        resolution,
        DEFAULT_HEIGHT_RANGE,
        0,
        0,
    )
}

/// Exact world height stored for a freshly created flat terrain (`0.0` m target).
pub fn exact_default_flat_height() -> f32 {
    exact_stored_height(0.0)
}

/// Encodes a flat `.terrain-tile` binary payload at `coord` filled with
/// `height` meters, including derived heightmap mips and baked normal map.
pub fn build_flat_tile_bytes(coord: UVec2, height: f32) -> Result<Vec<u8>, TileBlobError> {
    let resolution = DEFAULT_HEIGHTMAP_RESOLUTION;
    let texels = (resolution as usize) * (resolution as usize);
    let mut heightmap = vec![0u8; texels * DEFAULT_HEIGHTMAP_FORMAT.bytes_per_texel()];
    let heights = vec![height; texels];
    write_heights_region(
        &mut heightmap,
        DEFAULT_HEIGHTMAP_FORMAT,
        resolution,
        DEFAULT_HEIGHT_RANGE,
        TexelRect::new(0, 0, resolution, resolution),
        &heights,
    );
    let mut tile = new_terrain_tile_data(TerrainTileDataFields {
        coord,
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0u8; texels],
        normal_map: Vec::new(),
    });
    rebuild_derived_tile_data(
        &mut tile,
        DEFAULT_HEIGHTMAP_FORMAT,
        DEFAULT_HEIGHT_RANGE,
        DEFAULT_TILE_WORLD_SIZE,
    )?;
    encode_tile(&tile, DEFAULT_HEIGHTMAP_FORMAT)
}

/// Formats the `.acaciadata` TOML document for a newly created 4 x 4 terrain
/// referencing each tile's assigned `AssetId`.
pub fn format_terrain_data_toml(tiles: &[(UVec2, AssetId)]) -> String {
    let mut doc = format!(
        "type = \"acacia.terrain.terraindata\"\n\n\
         [terrain]\n\
         grid_size = [{}, {}]\n\
         tile_world_size = {:.1}\n\
         height_range = [{:.1}, {:.1}]\n\
         heightmap_resolution = {}\n\
         heightmap_format = \"r16_unorm\"\n\
         splatmap_resolution = {}\n\
         collision_resolution = 0\n\n\
         [physics]\n\
         friction = 1.0\n\
         restitution = 0.0\n\n\
         [physics.collision_filter]\n\
         membership = {}\n\
         mask = {}\n",
        DEFAULT_GRID_SIZE.x,
        DEFAULT_GRID_SIZE.y,
        DEFAULT_TILE_WORLD_SIZE,
        DEFAULT_HEIGHT_RANGE.0,
        DEFAULT_HEIGHT_RANGE.1,
        DEFAULT_HEIGHTMAP_RESOLUTION,
        DEFAULT_SPLATMAP_RESOLUTION,
        u32::MAX,
        u32::MAX,
    );
    for &(coord, tile_id) in tiles {
        let _ = write!(
            doc,
            "\n[[tiles]]\ncoord = [{}, {}]\ntile = \"{tile_id}\"\n",
            coord.x, coord.y
        );
    }
    doc
}

/// Creates a flat 4 x 4 x 64 m 3D terrain under `assets/terrains/<stem>.acaciadata`
/// with its 16 `.terrain-tile` files under `assets/terrains/<stem>/` in one
/// journaled undo step.
pub fn create_terrain3d_asset(session: &mut EditorSession, name: &str) -> (EditorCommandResult, Option<String>) {
    let project_path = session.snapshot().project_path;
    if project_path.is_empty() {
        return (
            EditorCommandResult::failed(
                "Create 3D terrain failed: no project is open.",
                "assets",
                EditorCommandErrorKind::State,
                Vec::new(),
            ),
            None,
        );
    }
    if !editor_package_capabilities_for_project(std::path::Path::new(&project_path)).can_create_terrain3d {
        return (
            EditorCommandResult::failed(
                "Create 3D terrain failed: enable the acacia-terrain3d package in this project first.",
                "assets",
                EditorCommandErrorKind::State,
                Vec::new(),
            ),
            None,
        );
    }

    let mut cx = session.edit_context();
    let outcome = cx.project(|service, state| {
        let _ = open_project_dir_from_state(state)?;
        let stem = normalize_asset_stem(name)?;
        let terrain_path = format!("assets/terrains/{stem}.acaciadata");

        let mut coords = Vec::with_capacity((DEFAULT_GRID_SIZE.x * DEFAULT_GRID_SIZE.y) as usize);
        let mut initial_files = Vec::with_capacity(coords.capacity());
        for y in 0..DEFAULT_GRID_SIZE.y {
            for x in 0..DEFAULT_GRID_SIZE.x {
                let coord = UVec2::new(x, y);
                let bytes = build_flat_tile_bytes(coord, 0.0)
                    .map_err(|err| EditorProjectError::IO(std::io::Error::other(err.to_string())))?;
                coords.push(coord);
                initial_files.push(NewProjectAssetFile {
                    path: format!("assets/terrains/{stem}/{stem}-x{x}-y{y}.terrain-tile"),
                    bytes,
                });
            }
        }

        let label = format!("Create 3D terrain {stem}");
        let (operation, _) = create_project_assets_journaled(service, state, &label, initial_files, |tile_ids| {
            let tiles: Vec<(UVec2, AssetId)> = coords
                .iter()
                .zip(tile_ids.iter())
                .map(|(&coord, (_, id))| (coord, *id))
                .collect();
            let toml = format_terrain_data_toml(&tiles);
            Ok(vec![NewProjectAssetFile {
                path: terrain_path.clone(),
                bytes: toml.into_bytes(),
            }])
        })?;
        Ok::<_, EditorProjectError>((operation, terrain_path))
    });

    cx.commit_with(
        outcome,
        "assets",
        &[
            EditorRefreshHint::Assets,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ],
        |_, path| {
            (
                format!("Created 3D terrain {path}."),
                format!("3D terrain {path} unchanged."),
            )
        },
        |_, _| {},
        |session, err| session.edit_context().report("Create 3D terrain failed", "assets", err),
    )
}
