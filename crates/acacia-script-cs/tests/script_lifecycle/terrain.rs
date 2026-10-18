//! A script reaches its node's native `Terrain3D` and reads it through the
//! terrain FFI: the managed wrapper must report the Rust component's samples
//! and configuration, not values of its own.

use super::*;
use acacia_core::{AssetId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_loader::Handle;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_terrain::ffi::{acacia_terrain_sample_normal, acacia_terrain_try_sample_height};
use acacia_terrain::{
    HeightmapFormat, HoleMask, StreamingConfig, Terrain3D, TerrainData, TerrainTile, TileData,
    TileState,
};
use glam::{UVec2, Vec2};

const RESOLUTION: u32 = 4;
const PROBE_X: f32 = 2.0;
const PROBE_Z: f32 = 1.0;
const FOUND: i32 = 1;
const SAME_AS_OF: i32 = 2;
const SAMPLED: i32 = 4;
const READ_CONFIG: i32 = 8;

pub(super) fn retain_exports() {
    use acacia_terrain::ffi as terrain;
    type HeightFn = unsafe extern "C" fn(FfiEntity, f32, f32, *mut f32) -> StatusCode;
    type NormalFn =
        unsafe extern "C" fn(FfiEntity, f32, f32, *mut f32, *mut f32, *mut f32) -> StatusCode;
    type PairF32Fn = unsafe extern "C" fn(FfiEntity, *mut f32, *mut f32) -> StatusCode;
    type PairU32Fn = unsafe extern "C" fn(FfiEntity, *mut u32, *mut u32) -> StatusCode;
    std::hint::black_box(terrain::acacia_terrain_try_sample_height as HeightFn);
    std::hint::black_box(terrain::acacia_terrain_sample_normal as NormalFn);
    std::hint::black_box(terrain::acacia_terrain_get_height_range as PairF32Fn);
    std::hint::black_box(terrain::acacia_terrain_get_grid_size as PairU32Fn);
    std::hint::black_box(terrain::acacia_terrain_get_resolutions as PairU32Fn);
    std::hint::black_box(
        terrain::acacia_terrain_get_layer_count as extern "C" fn(FfiEntity) -> i32,
    );
    std::hint::black_box(
        terrain::acacia_terrain_get_tile_world_size as extern "C" fn(FfiEntity) -> f32,
    );
}

/// A 1x1 grid of 4 m tiles over heights 0..100 with a 4x4 R16 heightmap.
fn terrain_data() -> TerrainData {
    TerrainData {
        grid_size: UVec2::ONE,
        tile_world_size: 4.0,
        height_range: (0.0, 100.0),
        heightmap_resolution: RESOLUTION,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: RESOLUTION,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    }
}

/// A tile rising along X, so the normal at the probe leans away from +Y.
fn sloped_tile() -> TileData {
    let mut heightmap = Vec::new();
    for _row in 0..RESOLUTION {
        for column in 0..RESOLUTION as u16 {
            heightmap.extend_from_slice(&(column * 0x0800).to_le_bytes());
        }
    }
    TileData {
        coord: UVec2::ZERO,
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(RESOLUTION),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    }
}

/// A 3D node carrying a loaded `Terrain3D` with one active tile child.
fn spawn_terrain_node(world: &mut World) -> Entity {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    let data = Handle::<TerrainData>::new(AssetId::new());
    assert!(data.set_loading());
    assert!(data.set_loaded(terrain_data()));
    let terrain = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
    world.add_component(
        terrain,
        Terrain3D {
            terrain_data: data,
            grid_size: UVec2::ONE,
            tile_world_size: 4.0,
            world_origin_xz: Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );

    let tile_data = Handle::<TileData>::new(AssetId::new());
    assert!(tile_data.set_loading());
    assert!(tile_data.set_loaded(sloped_tile()));
    let tile = world.spawn();
    world.add_component(
        tile,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(tile_data),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile, Parent(terrain));
    world.add_component(terrain, Children(vec![tile].into()));
    terrain
}

/// The height and normal the Rust FFI reports at the probe position.
fn native_samples(world: &mut World, terrain: Entity) -> (f32, [f32; 3]) {
    let _scope = acacia_script_cs::ffi::world_ptr::enter_world_ptr(world as *mut World)
        .expect("the terrain world must install");
    let entity = FfiEntity::from(terrain);
    let mut height = f32::NAN;
    let mut normal = [f32::NAN; 3];
    // SAFETY: every out pointer names one writable f32 on this stack frame.
    unsafe {
        assert_eq!(
            acacia_terrain_try_sample_height(entity, PROBE_X, PROBE_Z, &mut height),
            StatusCode::Ok
        );
        let [nx, ny, nz] = &mut normal;
        assert_eq!(
            acacia_terrain_sample_normal(entity, PROBE_X, PROBE_Z, nx, ny, nz),
            StatusCode::Ok
        );
    }
    (height, normal)
}

#[test]
fn script_samples_its_nodes_terrain_through_the_native_component() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let pointer = |name: &str| {
        runtime
            .get_function_pointer(&assembly_dll, helper_type, name)
            .unwrap_or_else(|error| panic!("{name} must be resolvable: {error:?}"))
    };
    // SAFETY: each pointer is the `UnmanagedCallersOnly` export of the same
    // name, whose signature the binding's type matches.
    let (create, result, error) = unsafe {
        let create: extern "C" fn() -> u64 = std::mem::transmute(pointer("CreateTerrainProbe"));
        let result: unsafe extern "C" fn(*mut f32, i32) -> i32 =
            std::mem::transmute(pointer("GetTerrainProbeResult"));
        let error: unsafe extern "C" fn(*mut u8, i32) -> i32 =
            std::mem::transmute(pointer("GetTerrainProbeError"));
        (create, result, error)
    };

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    let terrain = spawn_terrain_node(&mut world);
    let probe_type = managed_script_type_id("ScriptTestAssembly.TerrainProbe");
    register_script_type(&mut world, probe_type, "TerrainProbe", CallbackMask::ALL);
    let probe = create();
    assert_ne!(probe, 0);
    add_script_slot(
        &mut world,
        terrain,
        probe_type,
        probe,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);

    let mut values = [0.0f32; 11];
    // SAFETY: the export writes at most `values.len()` floats into `values`.
    let flags = unsafe { result(values.as_mut_ptr(), values.len() as i32) };
    let mut message = vec![0u8; 1024];
    // SAFETY: the export writes at most `message.len()` bytes into `message`.
    let length = unsafe { error(message.as_mut_ptr(), message.len() as i32) };
    let message = std::str::from_utf8(&message[..usize::try_from(length).unwrap_or(0)])
        .expect("the probe error is UTF-8")
        .to_owned();
    let expected = FOUND | SAME_AS_OF | SAMPLED | READ_CONFIG;
    assert_eq!(
        flags, expected,
        "TerrainProbe must get, sample and read its node's Terrain3D; flags={flags:#07b}, error={message:?}"
    );

    let (height, normal) = native_samples(&mut world, terrain);
    assert!(height > 0.0 && normal[0] < 0.0, "the probe sits on a slope");
    assert_eq!(
        values[0], height,
        "SampleHeight must return the Rust height"
    );
    assert_eq!(
        &values[1..4],
        &normal,
        "SampleNormal must return the Rust normal"
    );
    assert_eq!(
        &values[4..],
        &[1.0, 1.0, 4.0, 0.0, 100.0, RESOLUTION as f32, 0.0],
        "GridWidth, GridHeight, TileWorldSize, MinHeight, MaxHeight, HeightmapResolution and LayerCount must come from the Rust component"
    );
}
