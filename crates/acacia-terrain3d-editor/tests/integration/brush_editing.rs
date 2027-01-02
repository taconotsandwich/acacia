//! Integration tests for `Acacia.Editor.Session.Terrain3D.ApplyBrush`:
//! undo/redo of all 6 tools, Play refusal and post-Play recovery, world-space
//! transform conversion (translation, rotation, scale, parent chain, and
//! `WorldOriginXZ`), all-or-nothing multi-tile writes, zero-tile refusal,
//! `Flatten` strength/falloff semantics, cross-border seam continuity for
//! heights and normals, operation-scope batching, and Play C# height sampling.

use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_app::App;
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_binary::{Table, Value};
use acacia_core::{AssetId, HeightmapFormat};
use acacia_ecs::WorldTransform3D;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_editor::host::EditorHost;
use acacia_editor::session::{AssetCreation, EditorCommandStatus, EditorSession};
use acacia_editor::test_play_backend::Backend;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_loader::development::mount_project_imports;
use acacia_loader::{AssetLoaderPlugin, AssetServer, Handle};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D, write_node_file};
use acacia_script_cs::test_harness::install_fixture_world;
use acacia_terrain::engine::terrain3d::{
    terrain_tile_data_heightmap, terrain_tile_data_hole_mask, terrain_tile_data_normal_map, terrain_tile_data_splatmaps,
};
use acacia_terrain::tile_loader::payload::decode_tile;
use acacia_terrain::{
    Terrain3D, TerrainData, TerrainPlugin3D, TerrainSurface, TerrainTile, TerrainTileData, TileState,
    sample_height_nearest,
};
use acacia_terrain3d_editor::create::{
    DEFAULT_HEIGHT_RANGE, DEFAULT_HEIGHTMAP_FORMAT, DEFAULT_HEIGHTMAP_RESOLUTION, DEFAULT_TILE_WORLD_SIZE,
    exact_default_flat_height, exact_stored_height,
};
use glam::{Quat, UVec2, Vec3};
use uuid::Uuid;

const APPLY_BRUSH_API: &str = "Acacia.Editor.Session.Terrain3D.ApplyBrush";
const EXPECTED_PLAY_REFUSAL: &str = "3D terrain editing is refused while Play is active. Stop Play first.";

/// Minimal valid 1x1 white RGBA PNG used as an albedo texture for Paint tests.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D,
    0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

struct TerrainFixture {
    _dir: tempfile::TempDir,
    project_dir: PathBuf,
    session: EditorSession,
    terrain_id: AssetId,
    terrain_node_id: String,
}

impl TerrainFixture {
    fn new(name: &str) -> Self {
        Self::with_transform_and_origin(name, None, TransformData3D::default(), [0.0, 0.0])
    }

    fn with_transform_and_origin(
        name: &str,
        parent_transform: Option<TransformData3D>,
        terrain_transform: TransformData3D,
        world_origin_xz: [f32; 2],
    ) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let project_dir = dir.path().join(name);
        let mut session = crate::open_terrain3d_session(&project_dir);

        let create_res = session.create_and_select_asset(AssetCreation::Template {
            kind: "terrain3d",
            template: "",
        });
        assert_eq!(
            create_res.status,
            EditorCommandStatus::Succeeded,
            "{}",
            create_res.message
        );
        let terrain_id: AssetId = session
            .assets()
            .iter()
            .find(|entry| entry.path == "assets/terrains/Terrain3D.acaciadata")
            .expect("terrain asset")
            .id
            .parse()
            .expect("terrain UUID");

        let mut nodes = Vec::new();
        let parent_id = parent_transform.map(|transform| {
            let id = Uuid::new_v4();
            nodes.push(NodeData {
                id,
                name: "Parent".into(),
                order: 0,
                parent: None,
                dimension: Some("3d".into()),
                transform_3d: Some(transform),
                transform_2d: None,
                components: Table::new(),
                scripts: Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            });
            id
        });

        let terrain_node_uuid = Uuid::new_v4();
        let mut terrain_table = Table::new();
        terrain_table.insert("TerrainData".to_string(), Value::String(terrain_id.to_string()));
        terrain_table.insert("WorldOriginX".to_string(), Value::Float(f64::from(world_origin_xz[0])));
        terrain_table.insert("WorldOriginZ".to_string(), Value::Float(f64::from(world_origin_xz[1])));
        let mut components = Table::new();
        components.insert("Terrain3D".to_string(), Value::Table(terrain_table));
        nodes.push(NodeData {
            id: terrain_node_uuid,
            name: "Terrain".into(),
            order: 0,
            parent: parent_id,
            dimension: Some("3d".into()),
            transform_3d: Some(terrain_transform),
            transform_2d: None,
            components,
            scripts: Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        });

        let world_rel = "assets/worlds/terrain.acacia";
        let world_path = project_dir.join(world_rel);
        std::fs::create_dir_all(world_path.parent().expect("world parent")).expect("create worlds dir");
        write_node_file(
            &world_path,
            &NodeFile {
                header: NodeHeader {
                    id: Uuid::new_v4(),
                    name: "TerrainWorld".to_string(),
                    format_version: NODE_FILE_FORMAT,
                    settings: NodeSettings::default(),
                },
                nodes,
            },
        )
        .expect("write world file");

        let open_res = session.open_world(world_rel);
        assert_eq!(open_res.status, EditorCommandStatus::Succeeded, "{}", open_res.message);

        Self {
            _dir: dir,
            project_dir,
            session,
            terrain_id,
            terrain_node_id: terrain_node_uuid.to_string(),
        }
    }

    fn add_two_material_layers(&mut self) {
        let (tex_res, tex_id) =
            self.session
                .write_asset_bytes("assets/textures/albedo.png", TINY_PNG, "Create test albedo");
        assert_eq!(tex_res.status, EditorCommandStatus::Succeeded, "{}", tex_res.message);
        let tex_id = tex_id.expect("texture id");

        let terrain_path = "assets/terrains/Terrain3D.acaciadata";
        let existing = std::fs::read_to_string(self.project_dir.join(terrain_path)).expect("read terrain toml");
        let updated = format!(
            "{existing}\n\
             [[layers]]\n\
             name = \"Grass\"\n\
             albedo = \"{tex_id}\"\n\
             roughness = 0.8\n\
             tiling = [4.0, 4.0]\n\
             height_scale = 0.5\n\n\
             [[layers]]\n\
             name = \"Rock\"\n\
             albedo = \"{tex_id}\"\n\
             roughness = 0.7\n\
             tiling = [4.0, 4.0]\n\
             height_scale = 0.5\n"
        );
        let (write_res, _) = self
            .session
            .write_asset_bytes(terrain_path, updated.as_bytes(), "Add terrain layers");
        assert_eq!(
            write_res.status,
            EditorCommandStatus::Succeeded,
            "{}",
            write_res.message
        );
    }

    fn tile_path(&self, x: u32, y: u32) -> PathBuf {
        self.project_dir
            .join(format!("assets/terrains/Terrain3D/Terrain3D-x{x}-y{y}.terrain-tile"))
    }

    fn read_tile_bytes(&self, x: u32, y: u32) -> Vec<u8> {
        std::fs::read(self.tile_path(x, y)).expect("read tile file")
    }

    fn decode_tile(&self, x: u32, y: u32) -> TerrainTileData {
        decode_tile(&self.read_tile_bytes(x, y)).expect("decode tile")
    }

    fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        EditorHost::new().dispatch(&mut self.session, request)
    }

    fn brush_request(&self, operation: &str, position: [f32; 3], radius: f32) -> EditorHostRequest {
        EditorHostRequest::new(APPLY_BRUSH_API)
            .with_argument("node", self.terrain_node_id.clone().into())
            .with_argument("operation", operation.into())
            .with_argument(
                "position",
                EditorHostValue::List(
                    position
                        .into_iter()
                        .map(|v| EditorHostValue::F64(f64::from(v)))
                        .collect(),
                ),
            )
            .with_argument("radius", EditorHostValue::F64(f64::from(radius)))
    }
}

fn tile_height(tile: &TerrainTileData, x: u32, y: u32) -> f32 {
    sample_height_nearest(
        terrain_tile_data_heightmap(tile),
        DEFAULT_HEIGHTMAP_FORMAT,
        DEFAULT_HEIGHTMAP_RESOLUTION,
        DEFAULT_HEIGHT_RANGE,
        x,
        y,
    )
}

fn tile_normal_rgba(tile: &TerrainTileData, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * DEFAULT_HEIGHTMAP_RESOLUTION + x) * 4) as usize;
    let normals = terrain_tile_data_normal_map(tile);
    [normals[idx], normals[idx + 1], normals[idx + 2], normals[idx + 3]]
}

fn assert_ok(response: &EditorHostResponse, context: &str) {
    assert!(response.is_success(), "{context} failed: {:?}", response.error);
}

#[test]
fn apply_brush_undo_and_redo_all_six_operations() {
    let mut fx = TerrainFixture::new("brush-undo-six");
    fx.add_two_material_layers();

    // 1. SetHeight
    let before = fx.read_tile_bytes(0, 0);
    let res = fx.dispatch(
        fx.brush_request("setHeight", [32.0, 0.0, 32.0], 8.0)
            .with_argument("height", EditorHostValue::F64(18.0)),
    );
    assert_ok(&res, "setHeight");
    let after = fx.read_tile_bytes(0, 0);
    assert_ne!(before, after);
    assert_eq!(tile_height(&fx.decode_tile(0, 0), 32, 32), exact_stored_height(18.0));
    assert_eq!(fx.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), before);
    assert_eq!(fx.session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), after);

    // 2. AddHeight
    let before = fx.read_tile_bytes(0, 0);
    let res = fx.dispatch(
        fx.brush_request("addHeight", [32.0, 0.0, 32.0], 8.0)
            .with_argument("delta", EditorHostValue::F64(7.0))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    assert_ok(&res, "addHeight");
    let after = fx.read_tile_bytes(0, 0);
    assert_ne!(before, after);
    assert!((tile_height(&fx.decode_tile(0, 0), 32, 32) - 25.0).abs() < 0.02);
    assert_eq!(fx.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), before);
    assert_eq!(fx.session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), after);

    // 3. Smooth (over the sharp step created by SetHeight + AddHeight)
    let before = fx.read_tile_bytes(0, 0);
    let res = fx.dispatch(
        fx.brush_request("smooth", [40.0, 0.0, 32.0], 6.0)
            .with_argument("strength", EditorHostValue::F64(0.8))
            .with_argument("falloff", EditorHostValue::F64(2.0)),
    );
    assert_ok(&res, "smooth");
    let after = fx.read_tile_bytes(0, 0);
    assert_ne!(before, after);
    assert_eq!(fx.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), before);
    assert_eq!(fx.session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), after);

    // 4. Flatten
    let before = fx.read_tile_bytes(0, 0);
    let res = fx.dispatch(
        fx.brush_request("flatten", [32.0, 0.0, 32.0], 8.0)
            .with_argument("targetHeight", EditorHostValue::F64(5.0))
            .with_argument("strength", EditorHostValue::F64(0.5))
            .with_argument("falloff", EditorHostValue::F64(1.0)),
    );
    assert_ok(&res, "flatten");
    let after = fx.read_tile_bytes(0, 0);
    assert_ne!(before, after);
    assert_eq!(fx.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), before);
    assert_eq!(fx.session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), after);

    // 5. Paint (allocates chunk 0 if absent and paints layer 1)
    let before = fx.read_tile_bytes(0, 0);
    let res = fx.dispatch(
        fx.brush_request("paint", [32.0, 0.0, 32.0], 6.0)
            .with_argument("layerIndex", EditorHostValue::I64(1))
            .with_argument("strength", EditorHostValue::F64(1.0))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    assert_ok(&res, "paint");
    let after = fx.read_tile_bytes(0, 0);
    assert_ne!(before, after);
    let painted = fx.decode_tile(0, 0);
    let splats = terrain_tile_data_splatmaps(&painted);
    assert!(!splats.is_empty(), "paint must allocate splatmap chunk");
    let px = ((32 * DEFAULT_HEIGHTMAP_RESOLUTION + 32) * 4) as usize;
    assert_eq!(splats[0][px + 1], 255, "layer 1 must reach full weight at centre");
    assert_eq!(fx.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), before);
    assert_eq!(fx.session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), after);

    // 6. SetHole
    let before = fx.read_tile_bytes(0, 0);
    let res = fx.dispatch(
        fx.brush_request("setHole", [32.0, 0.0, 32.0], 4.0)
            .with_argument("isHole", EditorHostValue::Bool(true)),
    );
    assert_ok(&res, "setHole");
    let after = fx.read_tile_bytes(0, 0);
    assert_ne!(before, after);
    assert!(
        terrain_tile_data_hole_mask(&fx.decode_tile(0, 0))
            .is_hole(32, 32)
            .unwrap()
    );
    assert_eq!(fx.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), before);
    assert_eq!(fx.session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(fx.read_tile_bytes(0, 0), after);
}

#[test]
fn apply_brush_refused_during_play_and_recovers_after_play_ends() {
    let mut fx = TerrainFixture::new("brush-play-refusal");
    fx.session
        .install_play_backend(Backend::default())
        .expect("install test play backend");

    let enter = fx.session.enter_play_mode().expect("enter play mode");
    assert_eq!(enter.status, EditorCommandStatus::Succeeded, "{}", enter.message);

    let before = fx.read_tile_bytes(0, 0);
    let refused = fx.dispatch(
        fx.brush_request("setHeight", [32.0, 0.0, 32.0], 6.0)
            .with_argument("height", EditorHostValue::F64(15.0)),
    );
    let error = refused.error.expect("ApplyBrush must be refused while Play is active");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(error.message, EXPECTED_PLAY_REFUSAL);
    assert_eq!(fx.read_tile_bytes(0, 0), before, "refused edit must not touch disk");

    let exit = fx.session.exit_play_mode().expect("exit play mode");
    assert_eq!(exit.status, EditorCommandStatus::Succeeded, "{}", exit.message);

    // Without reloading project or world, editing works immediately after Play ends.
    let after_play = fx.dispatch(
        fx.brush_request("setHeight", [32.0, 0.0, 32.0], 6.0)
            .with_argument("height", EditorHostValue::F64(15.0)),
    );
    assert_ok(&after_play, "ApplyBrush after Play ends");
    assert_eq!(tile_height(&fx.decode_tile(0, 0), 32, 32), exact_stored_height(15.0));
}

#[test]
fn apply_brush_converts_moved_rotated_and_scaled_terrain_node_world_space() {
    // Parent at (100, 10, 50) scale (2, 1, 2); terrain at local (10, 5, 20)
    // scale (1, 2, 1) with WorldOriginXZ = (4, 6).
    // Combined world origin of node = (100 + 2*10, 10 + 1*5, 50 + 2*20) = (120, 15, 90),
    // combined scale = (2, 2, 2).
    // Local terrain vertex (16, h, 16) sits at node-local (20, h, 22)
    // -> world (120 + 2*20, 15 + 2*h, 90 + 2*22) = (160, 15 + 2*h, 134).
    let mut fx = TerrainFixture::with_transform_and_origin(
        "brush-transform",
        Some(TransformData3D {
            position: [100.0, 10.0, 50.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [2.0, 1.0, 2.0],
        }),
        TransformData3D {
            position: [10.0, 5.0, 20.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 2.0, 1.0],
        },
        [4.0, 6.0],
    );

    // World radius 6.0 m -> local radius 3.0 m. World target Y = 35.0 -> local (35 - 15)/2 = 10.0.
    let res = fx.dispatch(
        fx.brush_request("setHeight", [160.0, 0.0, 134.0], 6.0)
            .with_argument("height", EditorHostValue::F64(35.0)),
    );
    assert_ok(&res, "setHeight on moved/scaled terrain");
    let tile = fx.decode_tile(0, 0);
    assert_eq!(
        tile_height(&tile, 16, 16),
        exact_stored_height(10.0),
        "world (160, 35, 134) must map to local (16, 10, 16)"
    );
    assert_eq!(
        tile_height(&tile, 20, 16),
        exact_default_flat_height(),
        "local distance 4 m = world distance 8 m > world radius 6 m must stay untouched"
    );

    // AddHeight world delta = 10.0 m with Y scale 2.0 -> local delta 5.0 m -> local height 15.0 m.
    let add_res = fx.dispatch(
        fx.brush_request("addHeight", [160.0, 0.0, 134.0], 6.0)
            .with_argument("delta", EditorHostValue::F64(10.0))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    assert_ok(&add_res, "addHeight on scaled terrain");
    assert!(
        (tile_height(&fx.decode_tile(0, 0), 16, 16) - 15.0).abs() < 0.02,
        "world delta 10.0 at Y scale 2.0 must add 5.0 local height"
    );

    // Rotated 90 deg around Y: node-local (x, 0, z) -> world (z, 0, -x).
    let rot = Quat::from_rotation_y(FRAC_PI_2);
    let mut rot_fx = TerrainFixture::with_transform_and_origin(
        "brush-rotated",
        None,
        TransformData3D {
            position: [0.0, 0.0, 0.0],
            rotation: rot.to_array(),
            scale: [1.0, 1.0, 1.0],
        },
        [0.0, 0.0],
    );
    // Local (10, 0, 20) rotated +90 deg around Y lands at world (20, 0, -10).
    let rot_res = rot_fx.dispatch(
        rot_fx
            .brush_request("setHeight", [20.0, 0.0, -10.0], 3.0)
            .with_argument("height", EditorHostValue::F64(12.0)),
    );
    assert_ok(&rot_res, "setHeight on rotated terrain");
    assert_eq!(
        tile_height(&rot_fx.decode_tile(0, 0), 10, 20),
        exact_stored_height(12.0)
    );
    assert_eq!(
        tile_height(&rot_fx.decode_tile(0, 0), 20, 10),
        exact_default_flat_height()
    );

    // Zero scale must be refused cleanly.
    let mut zero_fx = TerrainFixture::with_transform_and_origin(
        "brush-zero-scale",
        None,
        TransformData3D {
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [0.0, 1.0, 1.0],
        },
        [0.0, 0.0],
    );
    let zero_res = zero_fx.dispatch(
        zero_fx
            .brush_request("setHeight", [16.0, 0.0, 16.0], 4.0)
            .with_argument("height", EditorHostValue::F64(5.0)),
    );
    assert!(!zero_res.is_success(), "zero scale terrain must be refused");
}

#[test]
fn apply_brush_all_or_nothing_multi_tile_and_zero_tile_refusal() {
    let mut fx = TerrainFixture::new("brush-atomic");
    let tile_00_before = fx.read_tile_bytes(0, 0);
    let tile_10_original = fx.read_tile_bytes(1, 0);

    // Corrupt tile (1, 0) on disk; border edit overlapping (0, 0) and (1, 0)
    // must fail naming the broken tile and leave (0, 0) untouched.
    let tile_10_path = fx.tile_path(1, 0);
    std::fs::write(&tile_10_path, b"not-a-valid-terrain-tile").expect("corrupt tile (1,0)");
    let corrupt_res = fx.dispatch(
        fx.brush_request("setHeight", [64.0, 0.0, 32.0], 8.0)
            .with_argument("height", EditorHostValue::F64(20.0)),
    );
    let err = corrupt_res.error.expect("corrupt sibling tile must fail");
    assert!(
        err.message.contains("x1-y0") || err.message.contains("(1, 0)"),
        "error must name the broken tile, got: {}",
        err.message
    );
    assert_eq!(
        fx.read_tile_bytes(0, 0),
        tile_00_before,
        "sibling tile (0, 0) must stay untouched when (1, 0) is corrupt"
    );

    // Remove tile (1, 0) from disk; border edit must fail naming it and leave (0, 0) untouched.
    std::fs::remove_file(&tile_10_path).expect("remove tile (1,0)");
    let missing_res = fx.dispatch(
        fx.brush_request("setHeight", [64.0, 0.0, 32.0], 8.0)
            .with_argument("height", EditorHostValue::F64(20.0)),
    );
    let err = missing_res.error.expect("missing sibling tile must fail");
    assert!(
        err.message.contains("x1-y0") || err.message.contains("(1, 0)"),
        "error must name the missing tile, got: {}",
        err.message
    );
    assert_eq!(
        fx.read_tile_bytes(0, 0),
        tile_00_before,
        "sibling tile (0, 0) must stay untouched when (1, 0) is missing"
    );

    // Restore tile (1, 0). An edit completely outside the terrain footprint must error.
    std::fs::write(&tile_10_path, &tile_10_original).expect("restore tile (1,0)");
    let oob_res = fx.dispatch(
        fx.brush_request("setHeight", [-40.0, 0.0, -40.0], 4.0)
            .with_argument("height", EditorHostValue::F64(10.0)),
    );
    assert!(
        !oob_res.is_success(),
        "edit touching zero tiles outside footprint must return an error"
    );
}

#[test]
fn apply_brush_flatten_strength_half_moves_centre_halfway_and_falloff_shapes_edge() {
    let mut fx = TerrainFixture::new("brush-flatten-half");

    // Linear falloff (1.0), strength 0.5, target 20.0 from flat 0.0.
    let res = fx.dispatch(
        fx.brush_request("flatten", [32.0, 0.0, 32.0], 8.0)
            .with_argument("targetHeight", EditorHostValue::F64(20.0))
            .with_argument("strength", EditorHostValue::F64(0.5))
            .with_argument("falloff", EditorHostValue::F64(1.0)),
    );
    assert_ok(&res, "flatten linear strength 0.5");
    let tile = fx.decode_tile(0, 0);
    let centre = tile_height(&tile, 32, 32);
    let mid = tile_height(&tile, 36, 32);
    let edge = tile_height(&tile, 40, 32);
    assert!(
        (centre - 10.0).abs() < 0.02,
        "flatten at strength 0.5 must move centre halfway to 20.0 (expected ~10.0, got {centre})"
    );
    assert!(
        (mid - 5.0).abs() < 0.02,
        "linear falloff at r/2 must move halfway of centre (expected ~5.0, got {mid})"
    );
    assert_eq!(
        edge,
        exact_default_flat_height(),
        "vertex at radius edge must stay flat"
    );

    // Constant falloff (0.0) at a fresh spot: both centre and r/2 move halfway (10.0).
    let const_res = fx.dispatch(
        fx.brush_request("flatten", [16.0, 0.0, 16.0], 8.0)
            .with_argument("targetHeight", EditorHostValue::F64(20.0))
            .with_argument("strength", EditorHostValue::F64(0.5))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    assert_ok(&const_res, "flatten constant strength 0.5");
    let tile = fx.decode_tile(0, 0);
    assert!((tile_height(&tile, 16, 16) - 10.0).abs() < 0.02);
    assert!((tile_height(&tile, 20, 16) - 10.0).abs() < 0.02);
}

#[test]
fn apply_brush_across_tile_border_has_no_seam_step_in_heights_or_normals() {
    let mut fx = TerrainFixture::new("brush-seam");

    // Sculpt a hill centred directly on the border x = 64.0 between (0, 0) and (1, 0).
    let raise_res = fx.dispatch(
        fx.brush_request("addHeight", [64.0, 0.0, 32.0], 12.0)
            .with_argument("delta", EditorHostValue::F64(24.0))
            .with_argument("falloff", EditorHostValue::F64(2.0)),
    );
    assert_ok(&raise_res, "addHeight across border");

    let t00 = fx.decode_tile(0, 0);
    let t10 = fx.decode_tile(1, 0);
    let last = DEFAULT_HEIGHTMAP_RESOLUTION - 1;
    assert!(
        tile_height(&t00, last, 32) > 20.0,
        "border vertex must have been raised"
    );
    for y in 0..DEFAULT_HEIGHTMAP_RESOLUTION {
        assert_eq!(
            tile_height(&t00, last, y),
            tile_height(&t10, 0, y),
            "height seam mismatch after addHeight at y={y}"
        );
        assert_eq!(
            tile_normal_rgba(&t00, last, y),
            tile_normal_rgba(&t10, 0, y),
            "baked normal seam mismatch after addHeight at y={y}"
        );
    }

    // Create an asymmetric mound on tile (0, 0) right beside the seam, then smooth
    // directly across the border so both sides must consult each other's interior columns.
    let asym = fx.dispatch(
        fx.brush_request("addHeight", [58.0, 0.0, 32.0], 10.0)
            .with_argument("delta", EditorHostValue::F64(15.0))
            .with_argument("falloff", EditorHostValue::F64(1.0)),
    );
    assert_ok(&asym, "asymmetric addHeight near border");

    let smooth_res = fx.dispatch(
        fx.brush_request("smooth", [64.0, 0.0, 32.0], 12.0)
            .with_argument("strength", EditorHostValue::F64(0.8))
            .with_argument("falloff", EditorHostValue::F64(2.0)),
    );
    assert_ok(&smooth_res, "smooth across border");

    let t00 = fx.decode_tile(0, 0);
    let t10 = fx.decode_tile(1, 0);
    for y in 0..DEFAULT_HEIGHTMAP_RESOLUTION {
        assert_eq!(
            tile_height(&t00, last, y),
            tile_height(&t10, 0, y),
            "height seam mismatch after smooth at y={y}"
        );
        assert_eq!(
            tile_normal_rgba(&t00, last, y),
            tile_normal_rgba(&t10, 0, y),
            "baked normal seam mismatch after smooth at y={y}"
        );
    }

    // Also verify runtime TerrainSurface::normal has no discontinuity across x = 64.0.
    let data =
        acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
            grid_size: UVec2::new(4, 4),
            tile_world_size: DEFAULT_TILE_WORLD_SIZE,
            height_range: DEFAULT_HEIGHT_RANGE,
            heightmap_resolution: DEFAULT_HEIGHTMAP_RESOLUTION,
            splatmap_resolution: DEFAULT_HEIGHTMAP_RESOLUTION,
            layers: Vec::new(),
            heightmap_format: HeightmapFormat::R16Unorm,
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tiles: BTreeMap::new(),
        });
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data_handle);
    acacia_loader::engine::handle_set_loaded(&data_handle, data);
    let terrain = Terrain3D::default().with_terrain_data_handle(data_handle);
    let make_active = |coord: UVec2, tile_data: TerrainTileData| {
        let h = Handle::<TerrainTileData>::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&h);
        acacia_loader::engine::handle_set_loaded(&h, tile_data);
        TerrainTile {
            coord,
            state: TileState::Active,
            tile_data: Some(h),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        }
    };
    let tiles = [make_active(UVec2::new(0, 0), t00), make_active(UVec2::new(1, 0), t10)];
    let surface = TerrainSurface::new(&terrain, tiles.iter()).expect("surface");
    let n_left = surface.normal(Vec3::new(63.99, 0.0, 32.0)).expect("left normal");
    let n_right = surface.normal(Vec3::new(64.01, 0.0, 32.0)).expect("right normal");
    assert!(
        (n_left - n_right).length() < 1e-4,
        "runtime TerrainSurface::normal must agree across seam: left={n_left:?}, right={n_right:?}"
    );
}

#[test]
fn apply_brush_operation_scope_groups_multiple_calls_into_one_undo_step() {
    let mut fx = TerrainFixture::new("brush-scope");
    let before_00 = fx.read_tile_bytes(0, 0);
    let before_10 = fx.read_tile_bytes(1, 0);

    let scope = fx.session.begin_operation_scope("Terrain sculpt stroke");
    let r1 = fx.dispatch(
        fx.brush_request("addHeight", [32.0, 0.0, 32.0], 6.0)
            .with_argument("delta", EditorHostValue::F64(10.0))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    assert_ok(&r1, "stroke call 1");
    let r2 = fx.dispatch(
        fx.brush_request("addHeight", [64.0, 0.0, 32.0], 6.0)
            .with_argument("delta", EditorHostValue::F64(12.0))
            .with_argument("falloff", EditorHostValue::F64(1.0)),
    );
    assert_ok(&r2, "stroke call 2");
    let r3 = fx.dispatch(
        fx.brush_request("setHole", [16.0, 0.0, 16.0], 3.0)
            .with_argument("isHole", EditorHostValue::Bool(true)),
    );
    assert_ok(&r3, "stroke call 3");
    let end = fx.session.end_operation_scope(scope);
    assert_eq!(end.status, EditorCommandStatus::Succeeded, "{}", end.message);

    let after_00 = fx.read_tile_bytes(0, 0);
    let after_10 = fx.read_tile_bytes(1, 0);
    assert_ne!(after_00, before_00);
    assert_ne!(after_10, before_10);

    assert_eq!(fx.session.next_undo_label(), Some("Terrain sculpt stroke"));
    assert_eq!(fx.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(
        fx.read_tile_bytes(0, 0),
        before_00,
        "single undo must revert tile (0, 0)"
    );
    assert_eq!(
        fx.read_tile_bytes(1, 0),
        before_10,
        "single undo must revert tile (1, 0)"
    );

    assert_eq!(fx.session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(
        fx.read_tile_bytes(0, 0),
        after_00,
        "single redo must restore tile (0, 0)"
    );
    assert_eq!(
        fx.read_tile_bytes(1, 0),
        after_10,
        "single redo must restore tile (1, 0)"
    );
}

#[test]
fn apply_brush_edit_then_play_csharp_samples_new_height() {
    let (host, assembly_dll) = crate::csharp_proofs::coreclr_host();
    let _serial = host.serial();
    let probe = crate::csharp_proofs::ProbeExports::resolve(host.runtime(), &assembly_dll);

    let mut fx = TerrainFixture::new("brush-e2e-play");
    let edit_res = fx.dispatch(
        fx.brush_request("setHeight", [2.0, 0.0, 1.0], 8.0)
            .with_argument("height", EditorHostValue::F64(25.0)),
    );
    assert_ok(&edit_res, "ApplyBrush setHeight before Play");

    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);
    app.world.register_component::<Children>("Children");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    acacia_terrain3d_ffi::register();
    let dispatcher = host.proxy_dispatcher(&assembly_dll).expect("ProxyDispatchPacket");
    install_fixture_world(&mut app.world, dispatcher);

    let store = Arc::new(ProjectImportStore::open(&fx.project_dir).expect("open import store"));
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        mount_project_imports(&mut server, store, ImportTarget::default()).expect("mount project imports");
    }

    let terrain_handle = app.world.resource::<AssetServer>().load::<TerrainData>(fx.terrain_id);
    crate::csharp_proofs::wait_loaded(&app, &terrain_handle, "Terrain3D.acaciadata");
    let terrain = crate::csharp_proofs::spawn_terrain_with_source(&mut app, terrain_handle);
    crate::csharp_proofs::wait_tile_active(&mut app, terrain, UVec2::ZERO);

    let (flags, values, error) = probe.run_on(&mut app.world, terrain);
    let expected_flags = crate::csharp_proofs::FOUND
        | crate::csharp_proofs::SAME_AS_OF
        | crate::csharp_proofs::SAMPLED
        | crate::csharp_proofs::READ_CONFIG;
    assert_eq!(
        flags, expected_flags,
        "Play C# TerrainProbe failed: flags={flags:#07b}, error={error:?}"
    );
    assert_eq!(
        values[0],
        exact_stored_height(25.0),
        "Play C# Terrain3D.SampleHeight must read the exact edited height"
    );
    let _ = Path::new(&fx.project_dir);
}

#[test]
fn apply_brush_paint_zero_strength_is_noop_and_validates_layer_count() {
    let mut fx = TerrainFixture::new("brush-paint-validation");
    let before = fx.read_tile_bytes(0, 0);

    // 0-layer terrain refuses layerIndex 0 on the route without modifying disk.
    let no_layers = fx.dispatch(
        fx.brush_request("paint", [32.0, 0.0, 32.0], 6.0)
            .with_argument("layerIndex", EditorHostValue::I64(0))
            .with_argument("strength", EditorHostValue::F64(1.0))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    let err = no_layers.error.expect("paint on 0-layer terrain must fail");
    assert_eq!(err.kind, EditorHostErrorKind::Validation);
    assert_eq!(fx.read_tile_bytes(0, 0), before);

    // Adding 2 layers accepts 0..2 and refuses layerIndex 2 on the route.
    fx.add_two_material_layers();
    let out_of_range = fx.dispatch(
        fx.brush_request("paint", [32.0, 0.0, 32.0], 6.0)
            .with_argument("layerIndex", EditorHostValue::I64(2))
            .with_argument("strength", EditorHostValue::F64(1.0))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    let err = out_of_range.error.expect("paint past layer count must fail");
    assert_eq!(err.kind, EditorHostErrorKind::Validation);
    assert_eq!(fx.read_tile_bytes(0, 0), before);

    // Zero-strength paint must not allocate splatmap chunks, modify tile bytes,
    // or push an undo step.
    let undo_before = fx.session.next_undo_label().map(str::to_owned);
    let zero_strength = fx.dispatch(
        fx.brush_request("paint", [32.0, 0.0, 32.0], 6.0)
            .with_argument("layerIndex", EditorHostValue::I64(1))
            .with_argument("strength", EditorHostValue::F64(0.0))
            .with_argument("falloff", EditorHostValue::F64(0.0)),
    );
    assert_ok(&zero_strength, "zero-strength paint");
    assert_eq!(
        fx.read_tile_bytes(0, 0),
        before,
        "zero-strength paint must leave tile bytes untouched"
    );
    assert!(
        terrain_tile_data_splatmaps(&fx.decode_tile(0, 0)).is_empty(),
        "zero-strength paint must not allocate a splatmap chunk"
    );
    assert_eq!(
        fx.session.next_undo_label().map(str::to_owned),
        undo_before,
        "zero-strength paint must not record an undo step"
    );
}
