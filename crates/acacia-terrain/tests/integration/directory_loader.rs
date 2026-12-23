//! Integration tests for the `.acaciadata/` directory composite
//! loader.
//!
//! The contract goes through filesystem I/O: a `terrain.toml` inside a
//! suffixed directory, tile blobs under `tiles/`, and layer textures under
//! `layers/`.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_core::{AssetId, HeightmapFormat};
use acacia_ecs::CollisionFilter;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_terrain::{
    ACACIA_TERRAIN_HEADER_FILE, ACACIA_TERRAIN_TILE_STEM, ACACIA_TERRAIN_TILES_DIR, Terrain3D, TerrainData,
    TerrainDirectoryLoader,
};
use glam::UVec2;

/// Per-test unique tempdir. Tests must clean up on success.
fn tempdir(stem: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("acacia_terrain_dirload_{stem}_{nanos}"));
    fs::create_dir_all(&dir).expect("create tempdir");
    dir
}

/// Common terrain.toml fixture: 2x2 grid, two layers using paths that
/// would point at `layers/<name>/albedo.png` under the parent dir.
const FIXTURE_TOML: &str = r#"
[terrain]
grid_size = [2, 2]
tile_world_size = 128.0
height_range = [0.0, 100.0]
heightmap_resolution = 65
heightmap_format = "R16Unorm"
splatmap_resolution = 65
collision_resolution = 33

[[layers]]
name = "grass"
albedo = "layers/grass/albedo.png"
normal = "layers/grass/normal.png"
roughness = 0.7
tiling = [4.0, 4.0]
height_scale = 0.5

[[layers]]
name = "rock"
albedo = "layers/rock/albedo.png"
roughness = 0.9
tiling = [2.0, 2.0]
height_scale = 0.8

[physics]
friction = 0.6
restitution = 0.1

[physics.collision_filter]
membership = 4294967295
mask = 4294967295
"#;

fn write_fixture_dir(tmp: &Path, name: &str) -> PathBuf {
    let dir = tmp.join(format!("{name}.acaciadata"));
    fs::create_dir_all(&dir).expect("create composite dir");
    fs::write(dir.join(ACACIA_TERRAIN_HEADER_FILE), FIXTURE_TOML).expect("write terrain.toml");
    dir
}

#[test]
fn directory_round_trips_through_load_directory() {
    let tmp = tempdir("round_trip");
    let dir = write_fixture_dir(&tmp, "MyTerrain");

    let data = TerrainDirectoryLoader::load_directory(&dir).expect("load directory composite");

    use acacia_terrain::engine::terrain3d as te;
    assert_eq!(te::terrain_data_grid_size(&data), UVec2::new(2, 2));
    assert_eq!(te::terrain_data_tile_world_size(&data), 128.0);
    assert_eq!(te::terrain_data_height_range(&data), (0.0, 100.0));
    assert_eq!(te::terrain_data_heightmap_resolution(&data), 65);
    assert_eq!(te::terrain_data_heightmap_format(&data), HeightmapFormat::R16Unorm);
    assert_eq!(te::terrain_data_splatmap_resolution(&data), 65);
    assert!((te::terrain_data_friction(&data) - 0.6).abs() < 1e-6);
    assert!((te::terrain_data_restitution(&data) - 0.1).abs() < 1e-6);

    // tile_path_prefix should resolve via `tile_asset_key` to a path
    // under `<dir>/tiles/`.
    let expected_prefix = dir
        .join(ACACIA_TERRAIN_TILES_DIR)
        .join(ACACIA_TERRAIN_TILE_STEM)
        .to_string_lossy()
        .into_owned();
    assert_eq!(te::terrain_data_tile_path_prefix(&data), expected_prefix);
    let key = te::terrain_data_tile_asset_key(&data, UVec2::new(1, 0)).expect("non-empty prefix should yield a key");
    // The prefix is a path in the platform's own separators, so the key's tail
    // is compared by components.
    assert!(
        Path::new(&key).ends_with(
            Path::new(ACACIA_TERRAIN_TILES_DIR).join(format!("{ACACIA_TERRAIN_TILE_STEM}-x1-y0.terrain-tile"))
        ),
        "tile_asset_key={key}",
    );

    // Layer handles must be populated with stable, non-NIL ids.
    let layers = te::terrain_data_layers(&data);
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].name, "grass");
    assert!(layers[0].albedo.id() != AssetId::NIL);
    assert!(layers[0].normal.is_some());
    assert!(layers[0].roughness_map.is_none());
    assert!(layers[0].height_map.is_none());
    assert_eq!(layers[1].name, "rock");
    assert!(layers[1].normal.is_none());
    // grass.albedo and rock.albedo refer to different paths, so the
    // deterministic-id derivation must produce different AssetIds.
    assert_ne!(layers[0].albedo.id(), layers[1].albedo.id());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_reads_the_collision_filter_table() {
    let tmp = tempdir("collision_filter");
    let dir = tmp.join("Filtered.acaciadata");
    fs::create_dir_all(&dir).unwrap();
    let toml = FIXTURE_TOML.replace(
        "membership = 4294967295\nmask = 4294967295",
        "membership = 2\nmask = 12",
    );
    fs::write(dir.join(ACACIA_TERRAIN_HEADER_FILE), toml).unwrap();

    let data = TerrainDirectoryLoader::load_directory(&dir).expect("load directory composite");
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    let terrain = Terrain3D::default().with_terrain_data(handle);
    assert_eq!(
        terrain.collision_filter(),
        Some(CollisionFilter {
            membership: 2,
            mask: 12,
        })
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_rejects_path_without_suffix() {
    let tmp = tempdir("no_suffix");
    // Same content, but the directory name is missing the suffix.
    let dir = tmp.join("MyTerrain");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(ACACIA_TERRAIN_HEADER_FILE), FIXTURE_TOML).unwrap();

    let err = TerrainDirectoryLoader::load_directory(&dir).expect_err("missing suffix must fail");
    assert!(matches!(err, AssetError::NotFound(_)), "got {err:?}");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_rejects_missing_terrain_toml() {
    let tmp = tempdir("missing_toml");
    let dir = tmp.join("Empty.acaciadata");
    fs::create_dir_all(&dir).unwrap();
    // No terrain.toml inside.

    let err = TerrainDirectoryLoader::load_directory(&dir).expect_err("missing toml must fail");
    match err {
        AssetError::NotFound(msg) => {
            assert!(
                msg.contains(ACACIA_TERRAIN_HEADER_FILE),
                "error should name the missing file, got {msg}",
            );
        }
        other => panic!("expected NotFound, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_rejects_non_existent_path() {
    // load_directory should NOT panic when handed a path that does
    // not exist at all (e.g. user typo).
    let bogus = std::env::temp_dir().join("acacia_terrain_no_such_dir.acaciadata");
    let _ = fs::remove_dir_all(&bogus);
    let err = TerrainDirectoryLoader::load_directory(&bogus).expect_err("non-existent path must fail cleanly");
    assert!(matches!(err, AssetError::NotFound(_)), "got {err:?}");
}

#[test]
fn directory_loader_rejects_file_with_dir_suffix() {
    // A plain file whose name ends with `.acaciadata` must not
    // be silently treated as a directory composite.
    let tmp = tempdir("file_not_dir");
    let path = tmp.join("Imposter.acaciadata");
    fs::write(&path, b"not a directory").unwrap();

    let err = TerrainDirectoryLoader::load_directory(&path).expect_err("file masquerading as composite dir must fail");
    assert!(matches!(err, AssetError::NotFound(_)), "got {err:?}");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_succeeds_when_tiles_dir_is_missing() {
    // Authoring iteration: the artist is editing terrain.toml but
    // hasn't run the tile-import step yet. The header must still
    // load — only the streaming side will fail later, with a clear
    // "tile not found" log.
    let tmp = tempdir("no_tiles");
    let dir = write_fixture_dir(&tmp, "InProgress");

    use acacia_terrain::engine::terrain3d as te;
    let data = TerrainDirectoryLoader::load_directory(&dir).expect("header should still load");
    assert_eq!(te::terrain_data_grid_size(&data), UVec2::new(2, 2));
    // tile_path_prefix still resolves to a path under tiles/ — the
    // streaming system will hit ENOENT at fetch time, not here.
    let expected_prefix = dir
        .join(ACACIA_TERRAIN_TILES_DIR)
        .join(ACACIA_TERRAIN_TILE_STEM)
        .to_string_lossy()
        .into_owned();
    assert_eq!(te::terrain_data_tile_path_prefix(&data), expected_prefix);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_produces_deterministic_layer_ids() {
    // Loading the same directory twice must produce the same layer
    // handle ids so downstream caches (eviction pool, C# handle
    // wrapper) see stable identity.
    let tmp = tempdir("deterministic");
    let dir = write_fixture_dir(&tmp, "Stable");

    let first = TerrainDirectoryLoader::load_directory(&dir).expect("first load");
    let second = TerrainDirectoryLoader::load_directory(&dir).expect("second load");

    use acacia_terrain::engine::terrain3d::terrain_data_layers;
    assert_eq!(terrain_data_layers(&first).len(), terrain_data_layers(&second).len());
    for (a, b) in terrain_data_layers(&first)
        .iter()
        .zip(terrain_data_layers(&second).iter())
    {
        assert_eq!(a.albedo.id(), b.albedo.id(), "albedo ids must be stable");
        assert_eq!(
            a.normal.as_ref().map(|h| h.id()),
            b.normal.as_ref().map(|h| h.id()),
            "normal ids must be stable",
        );
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_rejects_invalid_layer_path_with_backslashes() {
    let tmp = tempdir("backslash");
    let dir = tmp.join("WrongSlash.acaciadata");
    fs::create_dir_all(&dir).unwrap();
    let toml = r#"
[terrain]
grid_size = [1, 1]
tile_world_size = 64.0
height_range = [0.0, 10.0]
heightmap_resolution = 17
heightmap_format = "R16Unorm"
splatmap_resolution = 17
collision_resolution = 0

[[layers]]
name = "grass"
albedo = "layers\\grass\\albedo.png"
roughness = 0.5
tiling = [4.0, 4.0]
height_scale = 0.5

[physics]
friction = 1.0
restitution = 0.0

[physics.collision_filter]
membership = 4294967295
mask = 4294967295
"#;
    fs::write(dir.join(ACACIA_TERRAIN_HEADER_FILE), toml).unwrap();

    let err = TerrainDirectoryLoader::load_directory(&dir).expect_err("backslash path must be rejected");
    match err {
        AssetError::Deserialize(msg) => assert!(
            msg.contains("forward slashes"),
            "error should mention forward slashes, got {msg}",
        ),
        other => panic!("expected Deserialize, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_rejects_invalid_header_field() {
    // Confirms the strict directory loader runs semantic validation.
    let tmp = tempdir("bad_header");
    let dir = tmp.join("BadHeader.acaciadata");
    fs::create_dir_all(&dir).unwrap();
    let toml = r#"
layers = []

[terrain]
grid_size = [1, 1]
tile_world_size = 0.0
height_range = [0.0, 10.0]
heightmap_resolution = 17
heightmap_format = "R16Unorm"
splatmap_resolution = 17
collision_resolution = 0

[physics]
friction = 1.0
restitution = 0.0

[physics.collision_filter]
membership = 4294967295
mask = 4294967295
"#;
    fs::write(dir.join(ACACIA_TERRAIN_HEADER_FILE), toml).unwrap();

    let err = TerrainDirectoryLoader::load_directory(&dir).expect_err("zero tile size must fail");
    assert!(matches!(err, AssetError::Deserialize(_)), "got {err:?}");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_requires_every_v1_section() {
    let tmp = tempdir("missing_physics");
    let dir = tmp.join("MissingPhysics.acaciadata");
    fs::create_dir_all(&dir).unwrap();
    let toml = r#"
layers = []

[terrain]
grid_size = [1, 1]
tile_world_size = 64.0
height_range = [0.0, 10.0]
heightmap_resolution = 17
heightmap_format = "R16Unorm"
splatmap_resolution = 17
collision_resolution = 0
"#;
    fs::write(dir.join(ACACIA_TERRAIN_HEADER_FILE), toml).unwrap();

    let err = TerrainDirectoryLoader::load_directory(&dir).expect_err("missing required physics section must fail");
    let AssetError::Deserialize(message) = err else {
        panic!("expected deserialize error, got {err:?}");
    };
    assert!(message.contains("physics"), "unexpected error: {message}");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_loader_rejects_a_heightmap_resolution_off_two_to_the_n_plus_one() {
    let tmp = tempdir("bad_resolution");
    for resolution in [64, 66] {
        let dir = tmp.join(format!("Off{resolution}.acaciadata"));
        fs::create_dir_all(&dir).unwrap();
        let toml = FIXTURE_TOML.replace(
            "heightmap_resolution = 65",
            &format!("heightmap_resolution = {resolution}"),
        );
        fs::write(dir.join(ACACIA_TERRAIN_HEADER_FILE), toml).unwrap();

        let err = TerrainDirectoryLoader::load_directory(&dir).expect_err("tiles could not share edges");
        let AssetError::Deserialize(message) = err else {
            panic!("expected deserialize error, got {err:?}");
        };
        assert!(message.contains("power of two plus one"), "unexpected error: {message}");
    }

    let _ = fs::remove_dir_all(&tmp);
}
