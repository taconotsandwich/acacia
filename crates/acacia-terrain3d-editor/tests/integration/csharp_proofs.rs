//! End-to-end C# height-sampling proofs for an editor-created 4 x 4 x 64 m
//! 3D terrain:
//! - Proof 1: Editor Create -> Play C# `Terrain3D.SampleHeight` (exact stored
//!   height + live tile reimport update).
//! - Proof 2: Packed bundle -> loading `TerrainData` alone loads zero tiles ->
//!   player streams tile and C# `Terrain3D.SampleHeight` returns the exact
//!   stored height.

use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_asset::{ImportTarget, ProjectImportStore, encode_asset_group};
use acacia_core::{Asset, AssetId, AssetState, Entity, PackCompression, Vector3};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_ecs::{Transform3D, WorldTransform3D};
use acacia_editor::session::{AssetCreation, EditorCommandStatus};
use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use acacia_loader::development::mount_project_imports;
use acacia_loader::{AssetLoaderPlugin, AssetServer, BinaryCatalog, Handle, LocalProvider, compress};
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use acacia_script_cs::systems::script_update;
use acacia_script_cs::test_harness::{
    CoreClrTestHost, attach_script_slot, install_fixture_world, managed_script_type_id, register_script_type,
};
use acacia_scripting_build::script_test_assembly::{ScriptTestAssemblyPaths, build_script_test_assembly};
use acacia_scripting_core::script_host::CallbackMask;
use acacia_terrain::{
    StreamingConfig, Terrain3D, TerrainData, TerrainPlugin3D, TerrainStreamingSource, TerrainTile, TileState,
};
use acacia_terrain3d_editor::create::{build_flat_tile_bytes, exact_default_flat_height, exact_stored_height};
use glam::UVec2;

pub(crate) const FOUND: i32 = 1;
pub(crate) const SAME_AS_OF: i32 = 2;
pub(crate) const SAMPLED: i32 = 4;
pub(crate) const READ_CONFIG: i32 = 8;

type CreateProbeFn = extern "C" fn() -> u64;
type ProbeResultFn = unsafe extern "C" fn(*mut f32, i32) -> i32;
type ProbeErrorFn = unsafe extern "C" fn(*mut u8, i32) -> i32;

pub(crate) struct ProbeExports {
    create: CreateProbeFn,
    result: ProbeResultFn,
    error: ProbeErrorFn,
}

impl ProbeExports {
    pub(crate) fn resolve(runtime: &CoreClrRuntime, assembly_dll: &Path) -> Self {
        let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
        // SAFETY: each export matches the `UnmanagedCallersOnly` signature in
        // `ScriptTestAssembly.TestHelper`, and the shared runtime stays loaded.
        unsafe {
            Self {
                create: runtime
                    .get_function_pointer(assembly_dll, helper_type, "CreateTerrainProbe")
                    .expect("CreateTerrainProbe export"),
                result: runtime
                    .get_function_pointer(assembly_dll, helper_type, "GetTerrainProbeResult")
                    .expect("GetTerrainProbeResult export"),
                error: runtime
                    .get_function_pointer(assembly_dll, helper_type, "GetTerrainProbeError")
                    .expect("GetTerrainProbeError export"),
            }
        }
    }

    pub(crate) fn run_on(&self, world: &mut World, node: Entity) -> (i32, [f32; 11], String) {
        let probe_type = managed_script_type_id("ScriptTestAssembly.TerrainProbe");
        let mask = CallbackMask(CallbackMask::CB_START);
        register_script_type(world, probe_type, "TerrainProbe", mask);
        world
            .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
            .remove(node, probe_type);
        acacia_scripting_core::managed_component::remove(world, node, probe_type);
        let probe = (self.create)();
        assert_ne!(probe, 0);
        attach_script_slot(world, node, probe_type, probe, mask, false, true);
        script_update(world, 0.016);

        let mut values = [0.0f32; 11];
        // SAFETY: export writes at most `values.len()` floats.
        let flags = unsafe { (self.result)(values.as_mut_ptr(), values.len() as i32) };
        let mut message = vec![0u8; 1024];
        // SAFETY: export writes at most `message.len()` bytes.
        let length = unsafe { (self.error)(message.as_mut_ptr(), message.len() as i32) };
        let message = std::str::from_utf8(&message[..usize::try_from(length).unwrap_or(0)])
            .expect("probe error is UTF-8")
            .to_owned();
        (flags, values, message)
    }
}

fn staged() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        acacia_terrain3d_ffi::register();
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        build_script_test_assembly(&workspace).expect("stage ScriptTestAssembly")
    })
}

pub(crate) fn coreclr_host() -> (&'static CoreClrTestHost, PathBuf) {
    let paths = staged();
    let host = CoreClrTestHost::shared(&paths.runtime_config).expect("CoreCLR host init");
    (host, paths.assembly_dll.clone())
}

pub(crate) fn wait_loaded<T: Asset>(app: &App, handle: &Handle<T>, label: &str) {
    let server = app.world.resource::<AssetServer>();
    let deadline = Instant::now() + Duration::from_secs(5);
    while handle.state() == AssetState::Loading {
        assert!(Instant::now() < deadline, "{label} timed out");
        server.process_dependencies();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(handle.state(), AssetState::Loaded, "{label} failed to load");
}

pub(crate) fn wait_tile_active(app: &mut App, terrain: Entity, coord: UVec2) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.run_once();
        let active = app.world.get_component::<Children>(terrain).is_some_and(|children| {
            children.0.iter().any(|&child| {
                app.world.get_component::<TerrainTile>(child).is_some_and(|tile| {
                    tile.coord == coord
                        && tile.state == TileState::Active
                        && tile.tile_data.as_ref().is_some_and(|h| h.get().is_some())
                })
            })
        });
        if active {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("tile {coord:?} did not become active in time");
}

pub(crate) fn spawn_terrain_with_source(app: &mut App, terrain_handle: Handle<TerrainData>) -> Entity {
    let terrain = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.add_component(
        terrain,
        Terrain3D::default()
            .with_terrain_data_handle(terrain_handle)
            .with_streaming_config(
                StreamingConfig::default()
                    .with_load_distance(128.0)
                    .with_hysteresis_margin(16.0)
                    .with_memory_budget_mb(64)
                    .with_max_concurrent_loads(16)
                    .with_mip_streaming(true),
            )
            .unwrap(),
    );
    let source = app.world.spawn();
    app.world.add_component(source, TerrainStreamingSource {});
    app.world.add_component(
        source,
        Transform3D::identity()
            .with_local_position(Vector3::new(2.0, 0.0, 1.0))
            .to_world(),
    );
    terrain
}

#[test]
fn proof_1_editor_create_play_csharp_samples_exact_height_and_follows_tile_reimport() {
    let (host, assembly_dll) = coreclr_host();
    let _serial = host.serial();
    let probe = ProbeExports::resolve(host.runtime(), &assembly_dll);

    let dir = tempfile::tempdir().expect("tempdir");
    let project_dir = dir.path().join("proof1-play");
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
    let tile_0_0_entry = session
        .assets()
        .iter()
        .find(|entry| entry.path == "assets/terrains/Terrain3D/Terrain3D-x0-y0.terrain-tile")
        .expect("tile (0, 0) asset")
        .clone();

    // Boot Play App with live ProjectImportStore + CoreCLR scripting host.
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);
    app.world.register_component::<Children>("Children");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    acacia_terrain3d_ffi::register();
    let dispatcher = host.proxy_dispatcher(&assembly_dll).expect("ProxyDispatchPacket");
    install_fixture_world(&mut app.world, dispatcher);

    let store = Arc::new(ProjectImportStore::open(&project_dir).expect("open import store"));
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        mount_project_imports(&mut server, store, ImportTarget::default()).expect("mount project imports");
    }

    let terrain_handle = app.world.resource::<AssetServer>().load::<TerrainData>(terrain_id);
    wait_loaded(&app, &terrain_handle, "Terrain3D.acaciadata");
    let terrain = spawn_terrain_with_source(&mut app, terrain_handle);
    wait_tile_active(&mut app, terrain, UVec2::ZERO);

    let (flags, values, error) = probe.run_on(&mut app.world, terrain);
    let expected_flags = FOUND | SAME_AS_OF | SAMPLED | READ_CONFIG;
    assert_eq!(
        flags, expected_flags,
        "Play C# TerrainProbe failed: flags={flags:#07b}, error={error:?}"
    );
    assert_eq!(
        values[0],
        exact_default_flat_height(),
        "C# SampleHeight must match exact stored r16_unorm height for 0.0 m"
    );
    assert_eq!(&values[1..4], &[0.0, 1.0, 0.0], "flat terrain normal must point +Y");
    assert_eq!(
        &values[4..],
        &[4.0, 4.0, 64.0, -100.0, 100.0, 65.0, 0.0],
        "C# Terrain3D config must match the 4x4x64m TerrainData asset"
    );

    // Edit tile (0, 0) to 25.0 m, reimport in editor, refresh Play's live
    // import mount, and confirm C# sees the exact updated height.
    let updated_bytes = build_flat_tile_bytes(UVec2::ZERO, 25.0).expect("encode raised tile");
    std::fs::write(project_dir.join(&tile_0_0_entry.path), &updated_bytes).expect("write raised tile");
    let reimport_res = session.reimport_asset(&tile_0_0_entry.id);
    assert_eq!(
        reimport_res.status,
        EditorCommandStatus::Succeeded,
        "{}",
        reimport_res.message
    );

    let updated_store = Arc::new(ProjectImportStore::open(&project_dir).expect("reopen import store"));
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        mount_project_imports(&mut server, updated_store, ImportTarget::default()).expect("remount imports");
    }

    let expected_updated = exact_stored_height(25.0);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut updated_sample = values[0];
    while Instant::now() < deadline {
        app.run_once();
        let (next_flags, next_values, next_err) = probe.run_on(&mut app.world, terrain);
        assert_eq!(next_flags, expected_flags, "reimported probe failed: {next_err:?}");
        updated_sample = next_values[0];
        if updated_sample == expected_updated {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        updated_sample, expected_updated,
        "Play C# SampleHeight must follow the reimported tile height exactly"
    );
}

#[test]
fn proof_2_built_bundle_loads_zero_tiles_initially_and_csharp_samples_exact_height() {
    let (host, assembly_dll) = coreclr_host();
    let _serial = host.serial();
    let probe = ProbeExports::resolve(host.runtime(), &assembly_dll);

    let dir = tempfile::tempdir().expect("tempdir");
    let project_dir = dir.path().join("proof2-bundle");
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
    let tile_ids: Vec<AssetId> = session
        .assets()
        .iter()
        .filter(|entry| entry.path.ends_with(".terrain-tile"))
        .map(|entry| entry.id.parse().expect("tile UUID"))
        .collect();
    assert_eq!(tile_ids.len(), 16, "expected 16 tile assets");

    // Pack the imported terrain and 16 tiles into a player content group +
    // catalog.bin using the store's published outputs.
    let store = ProjectImportStore::open(&project_dir).expect("open import store");
    let target = ImportTarget::default();
    let manifest = store.manifest(&target).expect("manifest for default target");
    let published = manifest.published_outputs();

    struct PackedOutputRecord {
        id: AssetId,
        type_name: String,
        key: String,
        deps: Vec<AssetId>,
        bytes: Vec<u8>,
    }

    let mut raw_records: Vec<PackedOutputRecord> = Vec::with_capacity(published.len());
    for output in published {
        let entry = store.registry().lookup(output.asset_id).expect("registry entry");
        let bytes = store
            .read_output(&target, output.asset_id)
            .expect("read imported output")
            .expect("imported output bytes exist");
        raw_records.push(PackedOutputRecord {
            id: output.asset_id,
            type_name: output.type_name,
            key: entry.key().as_str().to_owned(),
            deps: output.dependencies,
            bytes,
        });
    }
    let compressed: Vec<Vec<u8>> = raw_records
        .iter()
        .map(|rec| compress(&rec.bytes, PackCompression::Lz4).expect("compress output"))
        .collect();
    let inputs: Vec<(AssetId, &[u8])> = raw_records
        .iter()
        .zip(&compressed)
        .map(|(rec, bytes)| (rec.id, bytes.as_slice()))
        .collect();
    let group = encode_asset_group(PackCompression::Lz4, &inputs).expect("encode content group");
    let catalog_entries: Vec<CatalogEntry> = raw_records
        .iter()
        .zip(group.records())
        .map(|(rec, record)| CatalogEntry {
            asset_id: rec.id,
            type_name: rec.type_name.clone(),
            content_group: GroupId(0),
            offset: record.offset,
            compressed_size: record.compressed_size,
            uncompressed_size: rec.bytes.len() as u32,
            dependencies: rec.deps.clone(),
            keys: vec![rec.key.clone()],
            labels: Vec::new(),
        })
        .collect();
    let descriptor = GroupDescriptor {
        id: GroupId(0),
        file: "default.group".to_owned(),
        compression: PackCompression::Lz4,
        always_loaded: false,
    };

    let bundle_data = dir.path().join("bundle/data");
    std::fs::create_dir_all(&bundle_data).expect("create bundle data dir");
    std::fs::write(bundle_data.join("default.group"), group.as_bytes()).expect("write group");
    let catalog_bytes = BinaryCatalog::encode(&catalog_entries, &[descriptor]).expect("encode catalog");
    std::fs::write(bundle_data.join("catalog.bin"), &catalog_bytes).expect("write catalog");

    // Boot player App using ONLY the packed BinaryCatalog + LocalProvider.
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);
    app.world.register_component::<Children>("Children");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    acacia_terrain3d_ffi::register();
    let dispatcher = host.proxy_dispatcher(&assembly_dll).expect("ProxyDispatchPacket");
    install_fixture_world(&mut app.world, dispatcher);
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        let loaded_catalog = BinaryCatalog::from_bytes(&std::fs::read(bundle_data.join("catalog.bin")).unwrap())
            .expect("decode catalog.bin");
        server.add_catalog(loaded_catalog);
        server.add_provider(LocalProvider::new(&bundle_data));
    }

    // Loading TerrainData alone must load ZERO tiles.
    let terrain_handle = app.world.resource::<AssetServer>().load::<TerrainData>(terrain_id);
    wait_loaded(&app, &terrain_handle, "bundled TerrainData");
    {
        let server = app.world.resource::<AssetServer>();
        for &tile_id in &tile_ids {
            assert!(
                server.get_untyped_handle(tile_id).is_none(),
                "loading TerrainData from bundle must load zero tiles, but {tile_id} was loaded"
            );
        }
    }

    let terrain = spawn_terrain_with_source(&mut app, terrain_handle);
    wait_tile_active(&mut app, terrain, UVec2::ZERO);

    let (flags, values, error) = probe.run_on(&mut app.world, terrain);
    let expected_flags = FOUND | SAME_AS_OF | SAMPLED | READ_CONFIG;
    assert_eq!(
        flags, expected_flags,
        "Bundled player C# TerrainProbe failed: flags={flags:#07b}, error={error:?}"
    );
    assert_eq!(
        values[0],
        exact_default_flat_height(),
        "bundled player C# SampleHeight must return the exact stored flat height"
    );
    assert_eq!(&values[1..4], &[0.0, 1.0, 0.0]);
    assert_eq!(&values[4..], &[4.0, 4.0, 64.0, -100.0, 100.0, 65.0, 0.0]);
}
