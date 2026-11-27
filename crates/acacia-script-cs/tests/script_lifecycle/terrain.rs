//! A script reaches its node's native `Terrain3D` and reads it through the
//! terrain FFI: the managed wrapper must report the Rust component's samples
//! and configuration, not values of its own.

use super::*;
use acacia_core::{AssetId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_loader::Handle;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;

use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
use acacia_terrain::{
    HeightmapFormat, HoleMask, StreamingConfig, Terrain3D, TerrainData, TerrainTile, TileData,
    TileState,
};
use acacia_terrain3d_ffi::ffi_types::FfiTerrainPhysics;
use acacia_terrain3d_ffi::ffi_types::FfiTerrainSettings;
use acacia_terrain3d_ffi::{acacia_terrain_sample_normal, acacia_terrain_try_sample_height};
use glam::{UVec2, Vec2};

const RESOLUTION: u32 = 4;
const PROBE_X: f32 = 2.0;
const PROBE_Z: f32 = 1.0;
const FOUND: i32 = 1;
const SAME_AS_OF: i32 = 2;
const SAMPLED: i32 = 4;
const READ_CONFIG: i32 = 8;

#[path = "terrain_physics.rs"]
mod physics;
#[path = "terrain_settings.rs"]
mod settings;
#[path = "terrain_streaming_source.rs"]
mod streaming_source;

pub(super) fn retain_exports() {
    use acacia_terrain3d_ffi as terrain;
    type HeightFn = extern "C" fn(FfiEntity, f32, f32, Out<'_, f32>) -> StatusCode;
    type NormalFn =
        extern "C" fn(FfiEntity, f32, f32, Out<'_, f32>, Out<'_, f32>, Out<'_, f32>) -> StatusCode;
    type PairF32Fn = extern "C" fn(FfiEntity, Out<'_, f32>, Out<'_, f32>) -> StatusCode;
    type PairU32Fn = extern "C" fn(FfiEntity, Out<'_, u32>, Out<'_, u32>) -> StatusCode;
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
    std::hint::black_box(
        terrain::acacia_terrain_get_physics
            as extern "C" fn(FfiEntity, Out<'_, FfiTerrainPhysics>) -> StatusCode,
    );
    std::hint::black_box(
        terrain::acacia_terrain_get_settings
            as extern "C" fn(FfiEntity, Out<'_, FfiTerrainSettings>) -> StatusCode,
    );
    std::hint::black_box(
        terrain::acacia_terrain_set_settings
            as extern "C" fn(FfiEntity, In<'_, FfiTerrainSettings>) -> StatusCode,
    );
    // `TerrainStreamingSource.Enabled`, which the streaming-source probe
    // reads and writes.
    std::hint::black_box(
        acacia_script_cs::ffi::component_probe::acacia_component_get_enabled
            as extern "C" fn(
                FfiEntity,
                u32,
                acacia_scripting_core::abi::Out<'_, FfiBool>,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::component_probe::acacia_component_set_enabled
            as extern "C" fn(FfiEntity, u32, FfiBool) -> StatusCode,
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

/// A 3D node carrying the `Terrain3D` that `terrain` builds around a
/// loaded handle to `data`.
fn spawn_terrain_root(
    world: &mut World,
    data: TerrainData,
    terrain: impl FnOnce(Handle<TerrainData>) -> Terrain3D,
) -> Entity {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    let handle = Handle::<TerrainData>::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(data));
    let node = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
    world.add_component(node, terrain(handle));
    node
}

/// A 3D node carrying a loaded `Terrain3D` with one active tile child.
fn spawn_terrain_node(world: &mut World) -> Entity {
    let terrain = spawn_terrain_root(world, terrain_data(), |terrain_data| Terrain3D {
        terrain_data,
        grid_size: UVec2::ONE,
        tile_world_size: 4.0,
        world_origin_xz: Vec2::ZERO,
        streaming_config: StreamingConfig::default(),
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    });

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
            pending_save: false,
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
    acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
        let entity = FfiEntity::from(terrain);
        let mut height = 0.0_f32;
        let mut normal = [0.0_f32; 3];
        assert_eq!(
            acacia_terrain_try_sample_height(entity, PROBE_X, PROBE_Z, Out::from(&mut height)),
            StatusCode::Ok
        );
        let [nx, ny, nz] = &mut normal;
        assert_eq!(
            acacia_terrain_sample_normal(
                entity,
                PROBE_X,
                PROBE_Z,
                Out::from(nx),
                Out::from(ny),
                Out::from(nz),
            ),
            StatusCode::Ok
        );
        (height, normal)
    })
    .expect("no world is bound")
}

type CreateProbeFn = extern "C" fn() -> u64;
type ProbeResultFn = unsafe extern "C" fn(*mut f32, i32) -> i32;
type ProbeErrorFn = unsafe extern "C" fn(*mut u8, i32) -> i32;

/// The `Create…`, `Get…Result` and `Get…Error` exports a probe script's
/// `TestHelper` entries provide.
struct ProbeExports {
    create: CreateProbeFn,
    result: ProbeResultFn,
    error: ProbeErrorFn,
}

impl ProbeExports {
    fn resolve(runtime: &CoreClrRuntime, assembly_dll: &Path, probe: &str) -> Self {
        let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
        let create = format!("Create{probe}");
        let result = format!("Get{probe}Result");
        let error = format!("Get{probe}Error");
        // SAFETY: each field names the `UnmanagedCallersOnly` export of the
        // same name, whose signature the field's type matches. `create` takes
        // no arguments, and the shared runtime stays loaded.
        unsafe {
            Self {
                create: runtime
                    .get_function_pointer(assembly_dll, helper_type, &create)
                    .unwrap_or_else(|e| panic!("{create} must be resolvable: {e:?}")),
                result: runtime
                    .get_function_pointer(assembly_dll, helper_type, &result)
                    .unwrap_or_else(|e| panic!("{result} must be resolvable: {e:?}")),
                error: runtime
                    .get_function_pointer(assembly_dll, helper_type, &error)
                    .unwrap_or_else(|e| panic!("{error} must be resolvable: {e:?}")),
            }
        }
    }

    /// Attach a fresh probe to `node` as `script_name` and run one update,
    /// which starts it. Probes implement only `IStart`.
    fn run_on(&self, world: &mut World, node: Entity, script_name: &str) {
        let probe_type = managed_script_type_id(&format!("ScriptTestAssembly.{script_name}"));
        let mask = CallbackMask(CallbackMask::CB_START);
        register_script_type(world, probe_type, script_name, mask);
        let probe = (self.create)();
        assert_ne!(probe, 0);
        add_script_slot(world, node, probe_type, probe, mask, false, true);
        script_update(world, 0.016);
    }

    /// The probe's flags, recorded values and caught exception message.
    fn read<const N: usize>(&self) -> (i32, [f32; N], String) {
        let mut values = [0.0f32; N];
        // SAFETY: the export writes at most `values.len()` floats into `values`.
        let flags = unsafe { (self.result)(values.as_mut_ptr(), values.len() as i32) };
        let mut message = vec![0u8; 1024];
        // SAFETY: the export writes at most `message.len()` bytes into `message`.
        let length = unsafe { (self.error)(message.as_mut_ptr(), message.len() as i32) };
        let message = std::str::from_utf8(&message[..usize::try_from(length).unwrap_or(0)])
            .expect("the probe error is UTF-8")
            .to_owned();
        (flags, values, message)
    }
}

#[test]
fn script_samples_its_nodes_terrain_through_the_native_component() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let probe = ProbeExports::resolve(shared_host().runtime(), &assembly_dll, "TerrainProbe");
    let terrain = spawn_terrain_node(&mut world);
    probe.run_on(&mut world, terrain, "TerrainProbe");

    let (flags, values, message) = probe.read::<11>();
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
