use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use acacia_asset::{AssetKey, ImportTarget, ImporterSettings, ProjectImportStore};

use acacia_import::{ArtifactChangeKind, ImportOutcome, ProjectImportService};

fn image_settings(
    import_service: &ProjectImportService,
    split: i64,
    splatmaps: &[&str],
    holes: &str,
    detail_density: &str,
) -> ImporterSettings {
    let defaults = import_service
        .catalog_snapshot()
        .expect("read importer catalog")
        .default_binding_for_source(Path::new("height.png"))
        .expect("image importer in worker catalog")
        .settings()
        .clone();
    let mut root = defaults.values().clone();
    root.insert(
        "asset_kind".to_string(),
        acacia_binary::Value::String("terrain".to_string()),
    );
    let terrain = root
        .get_mut("terrain")
        .and_then(acacia_binary::Value::as_table_mut)
        .expect("terrain settings table");
    terrain.insert("resolution".to_string(), acacia_binary::Value::Integer(5));
    terrain.insert("tile_world_size".to_string(), acacia_binary::Value::Float(4.0));
    terrain.insert(
        "height_range".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(-10.0),
            acacia_binary::Value::Float(90.0),
        ]),
    );
    terrain.insert(
        "format".to_string(),
        acacia_binary::Value::String("r32_float".to_string()),
    );
    terrain.insert(
        "r32_height_range".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(-10.0),
            acacia_binary::Value::Float(90.0),
        ]),
    );
    terrain.insert(
        "tile_coordinates".to_string(),
        acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(2), acacia_binary::Value::Integer(3)]),
    );
    terrain.insert(
        "splatmaps".to_string(),
        acacia_binary::Value::Array(
            splatmaps
                .iter()
                .map(|path| acacia_binary::Value::String((*path).to_string()))
                .collect(),
        ),
    );
    terrain.insert("holes".to_string(), acacia_binary::Value::String(holes.to_string()));
    terrain.insert(
        "detail_density".to_string(),
        acacia_binary::Value::String(detail_density.to_string()),
    );
    terrain.insert("split".to_string(), acacia_binary::Value::Integer(split));
    ImporterSettings::new(root).expect("valid terrain image settings")
}

fn write_heightmap(path: &Path, resolution: u32) {
    let image: image::GrayImage = image::ImageBuffer::from_fn(resolution, resolution, |x, y| {
        image::Luma([((x + y * resolution) % 256) as u8])
    });
    image::DynamicImage::ImageLuma8(image)
        .save(path)
        .expect("write heightmap");
}

fn terrain_service(project_root: &Path) -> ProjectImportService {
    crate::support::import_service(
        project_root,
        ImportTarget::default(),
        &["acacia-rendering", "acacia-terrain3d"],
    )
}

fn import_terrain(import_service: &ProjectImportService, source: &Path, settings: ImporterSettings) -> ImportOutcome {
    let mut transaction = import_service.begin().expect("begin terrain import");
    transaction
        .configure_importer_settings(source, settings)
        .expect("configure terrain image");
    let outcome = transaction.import_file(source).expect("import terrain");
    transaction.commit().expect("publish terrain import");
    outcome
}

#[test]
fn terrain_asset_kind_bakes_the_configured_tile() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    let import_service = terrain_service(project.path());
    let settings = image_settings(&import_service, 1, &[], "", "");

    let outcome = import_terrain(&import_service, &source, settings);
    let output = outcome
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.is_none())
        .expect("primary terrain output");
    assert_eq!(output.type_name, "acacia.terrain.tiledata");
}

#[test]
fn terrain_analysis_declares_configured_companions() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    for name in ["splat.png", "holes.png", "detail.png"] {
        write_heightmap(&asset_dir.join(name), 5);
    }
    let target = ImportTarget::default();
    let import_service = terrain_service(project.path());
    let settings = image_settings(&import_service, 1, &["splat.png"], "holes.png", "detail.png");

    import_terrain(&import_service, &source, settings);

    let store = ProjectImportStore::open(project.path()).expect("open project import store");
    let manifest = store.manifest(&target).expect("terrain target manifest");
    let source_key = AssetKey::project("assets/height.png").unwrap();
    let record = manifest.get(&source_key).expect("terrain import record");
    let inputs = record
        .action
        .source_inputs()
        .iter()
        .map(|input| input.source_key().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        inputs,
        [
            "project://assets/detail.png",
            "project://assets/holes.png",
            "project://assets/splat.png",
        ]
    );
}

#[test]
fn split_setting_emits_one_primary_and_three_subassets() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 9);
    let import_service = terrain_service(project.path());
    let settings = image_settings(&import_service, 2, &[], "", "");

    let outcome = import_terrain(&import_service, &source, settings);

    assert_eq!(outcome.artifacts.len(), 4);
    assert_eq!(
        outcome
            .artifacts
            .iter()
            .filter(|output| output.subasset.is_none())
            .count(),
        1
    );
    assert_eq!(
        outcome
            .artifacts
            .iter()
            .filter_map(|output| output.subasset.as_deref())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "tile/x3-y3.terrain-tile",
            "tile/x2-y4.terrain-tile",
            "tile/x3-y4.terrain-tile",
        ])
    );
    let coordinates = outcome
        .artifacts
        .iter()
        .map(|output| {
            let bytes = fs::read(&output.output_path).expect("read split tile");
            let tile = acacia_terrain::tile_loader::payload::decode_tile(&bytes).expect("decode split tile");
            acacia_terrain::engine::terrain3d::terrain_tile_data_coord(&tile).to_array()
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(coordinates, BTreeSet::from([[2, 3], [3, 3], [2, 4], [3, 4]]));
}

#[test]
fn editing_terrain_settings_marks_the_asset_stale_and_reimports_it() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    let import_service = terrain_service(project.path());
    let initial_settings = image_settings(&import_service, 1, &[], "", "");

    let initial = import_terrain(&import_service, &source, initial_settings);
    assert!(initial.executed);
    let initial_object = initial
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.is_none())
        .expect("initial primary terrain output")
        .object_sha256
        .clone();

    let mut changed_values = image_settings(&import_service, 1, &[], "", "").values().clone();
    let changed_terrain = changed_values
        .get_mut("terrain")
        .and_then(acacia_binary::Value::as_table_mut)
        .expect("changed terrain settings table");
    changed_terrain.insert("tile_world_size".to_string(), acacia_binary::Value::Float(8.0));
    let changed_settings = ImporterSettings::new(changed_values).expect("valid changed terrain settings");
    let configured_id = import_service
        .configure_importer_settings(&source, changed_settings)
        .expect("configure changed terrain settings");
    assert_eq!(configured_id, initial.asset_id);
    assert_eq!(
        import_service.stale_assets().expect("settings change stale check"),
        [initial.asset_id]
    );

    let outcomes = import_service.import_all().expect("reimport changed terrain settings");
    assert_eq!(outcomes.len(), 1);
    let changed = &outcomes[0];
    assert_eq!(changed.asset_id, initial.asset_id);
    assert!(changed.executed);
    let changed_object = changed
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.is_none())
        .expect("changed primary terrain output")
        .object_sha256
        .clone();
    assert_ne!(changed_object, initial_object);
    assert!(
        import_service
            .stale_assets()
            .expect("post-reimport stale check")
            .is_empty(),
        "the changed settings must be fully published"
    );
}

#[test]
fn unchanged_terrain_reimport_is_a_stable_skip() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let source = asset_dir.join("height.png");
    write_heightmap(&source, 5);
    let import_service = terrain_service(project.path());
    let settings = image_settings(&import_service, 1, &[], "", "");

    let initial = import_terrain(&import_service, &source, settings);
    assert!(initial.executed);
    let initial_artifacts = initial.artifacts.clone();
    assert!(
        import_service
            .stale_assets()
            .expect("initial terrain stale check")
            .is_empty()
    );

    let outcomes = import_service.import_all().expect("unchanged terrain reimport");
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].asset_id, initial.asset_id);
    assert!(outcomes[0].is_skipped());
    assert_eq!(outcomes[0].artifacts.len(), initial_artifacts.len());
    for (skipped, initial) in outcomes[0].artifacts.iter().zip(initial_artifacts) {
        assert_eq!(skipped.kind, ArtifactChangeKind::Unchanged);
        assert_eq!(skipped.asset_id, initial.asset_id);
        assert_eq!(skipped.subasset, initial.subasset);
        assert_eq!(skipped.type_name, initial.type_name);
        assert_eq!(skipped.output_path, initial.output_path);
        assert_eq!(skipped.object_sha256, initial.object_sha256);
        assert_eq!(skipped.dependencies, initial.dependencies);
    }
    assert!(
        import_service
            .stale_assets()
            .expect("unchanged terrain stale check")
            .is_empty()
    );
}

fn write_flat_tile_file(path: &Path, coord: [u32; 2], resolution: u32, raw_u16: u16) {
    let pixels = (resolution * resolution) as usize;
    let mut heightmap = Vec::with_capacity(pixels * 2);
    for _ in 0..pixels {
        heightmap.extend_from_slice(&raw_u16.to_le_bytes());
    }
    let mut tile = acacia_terrain::engine::terrain3d::new_terrain_tile_data(
        acacia_terrain::engine::terrain3d::TerrainTileDataFields {
            coord: coord.into(),
            heightmap,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: acacia_terrain::HoleMask::new(resolution),
            detail_density: vec![0u8; pixels],
            normal_map: Vec::new(),
        },
    );
    acacia_terrain::tile_loader::derived::rebuild_derived_tile_data(
        &mut tile,
        acacia_core::HeightmapFormat::R16Unorm,
        (-100.0, 100.0),
        64.0,
    )
    .expect("derive tile");
    let bytes = acacia_terrain::tile_loader::payload::encode_tile(&tile, acacia_core::HeightmapFormat::R16Unorm)
        .expect("encode tile");
    fs::write(path, bytes).expect("write .terrain-tile");
}

#[test]
fn terrain_data_acaciadata_imports_with_lazy_tiles_and_reverse_dependencies() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let albedo = asset_dir.join("grass.png");
    write_heightmap(&albedo, 4);
    let tile_path = asset_dir.join("world-x0-y0.terrain-tile");
    write_flat_tile_file(&tile_path, [0, 0], 5, 32768);
    let split_source = asset_dir.join("split.png");
    write_heightmap(&split_source, 9);

    let import_service = terrain_service(project.path());
    let albedo_out = import_service.import_file(&albedo).expect("import albedo");
    let tile_out = import_service.import_file(&tile_path).expect("import tile");
    let split_settings = image_settings(&import_service, 2, &[], "", "");
    let split_out = import_terrain(&import_service, &split_source, split_settings);
    let subasset_tile = split_out
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.as_deref() == Some("tile/x3-y3.terrain-tile"))
        .expect("split tile subasset");

    let terrain_path = asset_dir.join("world.acaciadata");
    fs::write(
        &terrain_path,
        format!(
            r#"
type = "acacia.terrain.terraindata"

[terrain]
grid_size = [2, 1]
tile_world_size = 64.0
height_range = [-100.0, 100.0]
heightmap_resolution = 5
heightmap_format = "r16_unorm"
splatmap_resolution = 5
collision_resolution = 0

[physics]
friction = 1.0
restitution = 0.0

[physics.collision_filter]
membership = 4294967295
mask = 4294967295

[[layers]]
name = "Grass"
albedo = "{albedo_id}"
roughness = 0.7
tiling = [4.0, 4.0]
height_scale = 0.5

[[tiles]]
coord = [0, 0]
tile = "{tile_id}"

[[tiles]]
coord = [1, 0]
tile = "project://assets/split.png#tile/x3-y3.terrain-tile"
"#,
            albedo_id = albedo_out.asset_id,
            tile_id = tile_out.asset_id,
        ),
    )
    .expect("write terrain acaciadata");

    let outcome = import_service.import_file(&terrain_path).expect("import TerrainData");
    assert_eq!(outcome.artifacts.len(), 1);
    let artifact = &outcome.artifacts[0];
    assert_eq!(artifact.type_name, "acacia.terrain.terraindata");
    assert_eq!(
        artifact.dependencies,
        vec![albedo_out.asset_id],
        "runtime dependencies must exclude streamed tiles"
    );

    let store = ProjectImportStore::open(project.path()).expect("open store");
    let manifest = store.manifest(&ImportTarget::default()).expect("manifest");
    assert_eq!(manifest.dependents_of(tile_out.asset_id), vec![outcome.asset_id]);
    assert_eq!(manifest.dependents_of(subasset_tile.asset_id), vec![outcome.asset_id]);

    let baked = fs::read(&artifact.output_path).expect("read baked TerrainData");
    let stored = acacia_terrain::TerrainDataLoader::decode_stored(&baked).expect("decode baked TerrainData");
    assert_eq!(stored.tiles.len(), 2);
    assert_eq!(stored.tiles[0].tile, tile_out.asset_id);
    assert_eq!(stored.tiles[1].tile, subasset_tile.asset_id);
}

#[test]
fn terrain_data_acaciadata_requires_terrain3d_package() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let terrain_path = asset_dir.join("disabled.acaciadata");
    fs::write(
        &terrain_path,
        r#"
type = "acacia.terrain.terraindata"
layers = []
tiles = []

[terrain]
grid_size = [1, 1]
tile_world_size = 64.0
height_range = [-100.0, 100.0]
heightmap_resolution = 5
heightmap_format = "r16_unorm"
splatmap_resolution = 5
collision_resolution = 0

[physics]
friction = 1.0
restitution = 0.0

[physics.collision_filter]
membership = 4294967295
mask = 4294967295
"#,
    )
    .expect("write terrain acaciadata");

    let import_service = crate::support::import_service(project.path(), ImportTarget::default(), &[]);
    let err = import_service
        .import_file(&terrain_path)
        .expect_err("TerrainData must fail when acacia-terrain3d package is disabled");
    assert!(
        err.to_string().contains("acacia-terrain3d"),
        "expected package requirement error, got: {err}"
    );
}

#[test]
fn editing_one_tile_in_256_tile_terrain_keeps_terrain_output_unchanged() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    let tiles_dir = asset_dir.join("tiles");
    fs::create_dir_all(&tiles_dir).unwrap();

    let mut tiles_toml = String::new();
    for y in 0..16u32 {
        for x in 0..16u32 {
            let name = format!("t-x{x}-y{y}.terrain-tile");
            write_flat_tile_file(&tiles_dir.join(&name), [x, y], 5, 32768);
            tiles_toml.push_str(&format!(
                "[[tiles]]\ncoord = [{x}, {y}]\ntile = \"project://assets/tiles/{name}\"\n"
            ));
        }
    }
    let terrain_path = asset_dir.join("big.acaciadata");
    fs::write(
        &terrain_path,
        format!(
            r#"
type = "acacia.terrain.terraindata"
layers = []

[terrain]
grid_size = [16, 16]
tile_world_size = 64.0
height_range = [-100.0, 100.0]
heightmap_resolution = 5
heightmap_format = "r16_unorm"
splatmap_resolution = 5
collision_resolution = 0

[physics]
friction = 1.0
restitution = 0.0

[physics.collision_filter]
membership = 4294967295
mask = 4294967295

{tiles_toml}
"#
        ),
    )
    .expect("write 256-tile TerrainData");

    let import_service = terrain_service(project.path());
    let initial = import_service
        .import_all()
        .expect("initial import of 256 tiles + terrain");
    assert_eq!(initial.len(), 257);
    let terrain_initial = initial
        .iter()
        .find(|o| o.artifacts.iter().any(|a| a.type_name == "acacia.terrain.terraindata"))
        .expect("initial terrain outcome");
    let terrain_sha = terrain_initial.artifacts[0].object_sha256.clone();

    let edited_tile = tiles_dir.join("t-x0-y0.terrain-tile");
    write_flat_tile_file(&edited_tile, [0, 0], 5, 49152);
    let completion = import_service
        .import_files_with_progress(
            std::slice::from_ref(&edited_tile),
            acacia_import::ImportOptions::default(),
            &acacia_import::ImportBatchCancellation::default(),
            |_| {},
        )
        .expect("reimport single edited tile");
    let acacia_import::ImportBatchCompletion::Published { outcomes, .. } = completion else {
        panic!("expected published completion");
    };
    let executed_count = outcomes.iter().filter(|o| o.executed).count();
    let terrain_outcome = outcomes
        .iter()
        .find(|o| o.asset_id == terrain_initial.asset_id)
        .expect("TerrainData re-evaluated when a referenced tile changed");
    assert_eq!(terrain_outcome.artifacts[0].object_sha256, terrain_sha);
    assert_eq!(terrain_outcome.artifacts[0].kind, ArtifactChangeKind::Unchanged);
    assert_eq!(
        executed_count, 2,
        "only the edited tile and TerrainData should execute; the other 255 tiles stay skipped"
    );
}
