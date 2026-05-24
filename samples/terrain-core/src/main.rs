//! terrain-core sample binary.
//!
//! End-to-end smoke test for the `acacia-terrain` crate. Boots an [`App`],
//! adds [`AssetLoaderPlugin`] + [`TerrainPlugin`], generates a tiny 2x2
//! tile terrain on disk under a tempdir, wires the
//! [`DevelopmentCatalog`] + [`DevelopmentProvider`] pair so the
//! streaming system can locate the encoded `.terrain-tile` blobs via
//! `AssetServer::load_key`, spawns a camera + terrain entity, and runs
//! N frames (default 10, override with `--frames N` or the
//! `ACACIA_TERRAIN_SAMPLE_FRAMES` env var).
//!
//! The sample asserts engine **state** rather than pixels — per the
//! V1 terrain asset invariants exercised by the focused gate. It is headless and self-contained: no window, no GPU, no
//! committed binary blobs. Suitable for CI.
//!
//! Assertions after N frames:
//!   * Exactly one [`Terrain`] entity is present in the world.
//!   * `grid_size.x * grid_size.y` [`TerrainTile`] child entities were
//!     spawned by `terrain_streaming_system` (4 for the 2x2 demo).
//!   * Every tile carries a non-`None` tile_data handle (proves the
//!     streaming system invoked `AssetServer::load_key`).
//!   * At least one tile reached [`TileState::Active`] (proves the
//!     state machine walked the full
//!     `Unloaded -> Loading -> Loaded -> Active` chain).
//!   * At least one tile received a [`TerrainCollider`] marker (proves
//!     `sync_terrain_colliders_system` observed the Active transition
//!     and produced a physics collider).
//!
//! Headless rendering note: this sample deliberately does **not** load
//! `TerrainRenderPlugin`. That plugin requires `RenderPipeline`,
//! `GpuDevice`, and a wgpu surface, which would force a window and
//! block CI. The data path it covers — streaming, tile decode, GPU
//! slot bookkeeping (which is CPU-side and tested in
//! `multi_terrain.rs`), collider sync — is exactly the "visual smoke"
//! the audit calls for: proof that the full pipeline runs end-to-end
//! without stuck states or crashes.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::{Component, GlobalTransform3D, LocalTransform3D, World};
use acacia_loader::{
    AssetLoaderPlugin, AssetServer, DevelopmentCatalog, DevelopmentProvider, Handle, HandleState,
};
use acacia_render::camera::{Camera3D, CameraRenderType};
use acacia_terrain::tile_loader::encode_tile;
use acacia_terrain::{
    HeightmapFormat, HoleMask, StreamingConfig, Terrain, TerrainCollider, TerrainData,
    TerrainPlugin, TerrainTile, TerrainTileData, TileState,
};
use glam::{Quat, UVec2, Vec2, Vec3};

/// Resolution of the demo heightmap (vertices per edge per tile). Kept
/// small so the encoded blobs round-trip in microseconds and don't
/// stress IO during CI.
const TILE_RESOLUTION: u32 = 33;
/// 2x2 tile grid (4 tiles total). Mirrors `example.terrain` so the
/// sample uses the same layout authors will see in the shipped asset.
const GRID: UVec2 = UVec2::new(2, 2);
/// Tile world size in metres. 64 m gives the 4-tile demo a 128 m x
/// 128 m footprint.
const TILE_WORLD_SIZE: f32 = 64.0;
/// Default number of frames to run. Picked empirically: the streaming
/// state machine needs 3 ticks to push a tile from `Unloaded` to
/// `Active` (one per state transition) and the asset server's tokio
/// runtime takes a couple more for the disk read to complete. 10
/// frames gives generous headroom.
const DEFAULT_FRAMES: u32 = 10;
/// Soft cap on the wall-clock spent waiting for tile assets to load.
/// CI agents on slow disks should still finish within seconds.
const ASSET_WAIT_TIMEOUT: Duration = Duration::from_secs(5);
/// Stem under `tile_path_prefix` — also used to name the on-disk
/// `.terrain-tile` files (`{prefix}-x{X}-y{Y}.terrain-tile`).
const TILE_PREFIX: &str = "smoke";

fn main() -> ExitCode {
    match run() {
        Ok(()) => {
            println!("Terrain smoke test PASSED");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Terrain smoke test FAILED: {err}");
            let mut cause = err.source();
            while let Some(c) = cause {
                eprintln!("  caused by: {c}");
                cause = c.source();
            }
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let frames = parse_frame_count()?;
    let tile_dir = tempdir("terrain_core")?;
    println!("acacia-terrain-core sample");
    println!("  frames = {frames}");
    println!("  tile dir = {}", tile_dir.display());
    println!(
        "  grid = {}x{}, tile_world_size = {} m, resolution = {} verts/edge",
        GRID.x, GRID.y, TILE_WORLD_SIZE, TILE_RESOLUTION,
    );

    // 1. Write encoded `.terrain-tile` blobs to the tempdir. The
    //    streaming system will resolve them by catalog key via the
    //    `DevelopmentProvider` we register below.
    let tile_ids = write_tile_blobs(&tile_dir)?;
    println!("  wrote {} tile blob(s) to disk", tile_ids.len());

    // 2. Build the engine.
    let mut app = build_app(&tile_dir, &tile_ids);
    let terrain_entity = spawn_scene(&mut app);
    println!("  spawned terrain entity {:?}", terrain_entity);

    // 3. Drive the schedule for `frames` frames. Each tick advances:
    //      - asset loader event drain (built-in to AssetLoaderPlugin)
    //      - terrain streaming (TerrainPlugin, EarlyUpdate)
    //      - collider sync (TerrainPlugin, EarlyUpdate)
    //    The asset server runs blob IO on its own tokio runtime, so
    //    we sleep briefly between ticks to give it time to deliver.
    let start = Instant::now();
    for i in 0..frames {
        app.update();
        if i + 1 < frames {
            std::thread::sleep(Duration::from_millis(20));
        }
        if start.elapsed() > ASSET_WAIT_TIMEOUT {
            return Err(format!(
                "ran past {}s wall-clock budget without finishing the frame loop",
                ASSET_WAIT_TIMEOUT.as_secs(),
            )
            .into());
        }
    }
    println!(
        "  drove the schedule for {frames} frames in {:.2?}",
        start.elapsed(),
    );

    // 4. Assertions. Anything below this point that panics or returns
    //    an `Err` flips the sample's exit code to 1.
    assert_pipeline_reached_steady_state(&app.world, terrain_entity)?;

    // Tempdir cleanup is best-effort: a failure here is not fatal,
    // but we report it so dirty-temp regressions are visible.
    if let Err(err) = fs::remove_dir_all(&tile_dir) {
        eprintln!(
            "warning: could not clean tempdir {}: {err}",
            tile_dir.display(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// CLI + env parsing
// ---------------------------------------------------------------------------

fn parse_frame_count() -> Result<u32, Box<dyn Error>> {
    // Order: explicit `--frames N` arg > env var > built-in default.
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--frames" => {
                let value = args
                    .next()
                    .ok_or("--frames requires a positive integer argument")?;
                return value
                    .parse::<u32>()
                    .map_err(|e| format!("--frames {value}: {e}").into());
            }
            // `--headless` is documented as a no-op so CI invocations
            // can pass it without surprises. The sample is always
            // headless; the flag exists for symmetry with the
            // expected sample CLI shape.
            "--headless" => continue,
            other => {
                return Err(format!(
                    "unknown argument: {other}. Usage: \
                                    acacia-terrain-core [--frames N] [--headless]"
                )
                .into());
            }
        }
    }
    if let Ok(env) = std::env::var("ACACIA_TERRAIN_SAMPLE_FRAMES") {
        return env
            .parse::<u32>()
            .map_err(|e| format!("ACACIA_TERRAIN_SAMPLE_FRAMES={env}: {e}").into());
    }
    Ok(DEFAULT_FRAMES)
}

// ---------------------------------------------------------------------------
// Disk I/O — encoded tile blobs
// ---------------------------------------------------------------------------

/// Per-run unique tempdir under the OS temp dir. The caller is
/// responsible for cleanup.
fn tempdir(stem: &str) -> Result<PathBuf, Box<dyn Error>> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("acacia_{stem}_{pid}_{nanos}"));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Generate one encoded `.terrain-tile` blob per tile in the demo
/// grid and write it to `dir`. Returns the list of
/// `(coord, filename, AssetId)` tuples the asset catalog needs to
/// expose so `terrain_streaming_system` can resolve each tile by key.
fn write_tile_blobs(dir: &Path) -> Result<Vec<(UVec2, String, AssetId)>, Box<dyn Error>> {
    let mut out = Vec::new();
    for y in 0..GRID.y {
        for x in 0..GRID.x {
            let coord = UVec2::new(x, y);
            let bytes = encode_flat_tile(coord)?;
            let filename = format!("{TILE_PREFIX}-x{}-y{}.terrain-tile", coord.x, coord.y);
            fs::write(dir.join(&filename), &bytes)?;
            out.push((coord, filename, AssetId::new()));
        }
    }
    Ok(out)
}

/// Encode a deterministic, flat-terrain tile at `coord`. The
/// heightmap is all-zero so the round-trip can validate exact bytes
/// without driving the noise generators.
fn encode_flat_tile(coord: UVec2) -> Result<Vec<u8>, Box<dyn Error>> {
    let pixels = (TILE_RESOLUTION * TILE_RESOLUTION) as usize;
    let tile = TerrainTileData {
        coord,
        heightmap: vec![0u8; pixels * 2], // R16Unorm = 2 bytes per texel.
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(TILE_RESOLUTION),
        detail_density: vec![0u8; pixels],
        normal_map: Vec::new(),
    };
    encode_tile(&tile, HeightmapFormat::R16Unorm).map_err(|e| e.into())
}

// ---------------------------------------------------------------------------
// App bootstrap
// ---------------------------------------------------------------------------

fn build_app(tile_dir: &Path, tile_ids: &[(UVec2, String, AssetId)]) -> App {
    let mut app = App::new();

    // AssetLoaderPlugin creates the `AssetServer` resource and
    // registers the loader-tick + ref-count systems on EarlyUpdate.
    app.add_plugin(AssetLoaderPlugin);
    // TerrainPlugin registers terrain components + loaders and
    // schedules the streaming/collider-sync systems on EarlyUpdate.
    app.add_plugin(TerrainPlugin);

    // Camera + hierarchy components — TerrainPlugin's "active
    // camera" resolver borrows `Camera3D` and `GlobalTransform3D` to
    // pick the streaming reference point. `Children` and `Parent`
    // are touched by `spawn_tiles_for_terrain` via
    // `World::set_parent` and by the collider sync system, so all
    // four must be registered before the schedule runs. Mirrors
    // the harness in `TerrainPlugin`'s plugin-level tests.
    app.world.register_component::<Camera3D>("Camera3D");
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app.world
        .register_component::<LocalTransform3D>("LocalTransform3D");
    app.world.register_component::<Children>("Children");
    app.world.register_component::<Parent>("Parent");

    // Wire the asset catalog + provider. Without these, the
    // streaming system falls through to a synthetic-handle path and
    // tiles never finish loading. The catalog maps a stable
    // `AssetId` to (type_name, cache_file, key); the key is what the
    // streaming system passes to `AssetServer::load_key`.
    {
        let server = app.world.resource_mut::<AssetServer>();
        let mut catalog = DevelopmentCatalog::new();
        for (_, filename, id) in tile_ids {
            catalog.register(*id, "TerrainTileData", filename, Some(filename));
        }
        server.add_catalog(catalog);
        server.add_provider(DevelopmentProvider::new(tile_dir));
    }

    app
}

fn spawn_scene(app: &mut App) -> Entity {
    // Camera at the grid centre (the 2x2 grid covers
    // [0, 128]^2 m, so the centre is at (64, 64) on the XZ plane).
    // Height does not matter — the streaming system uses the XZ
    // projection.
    let centre = TILE_WORLD_SIZE * GRID.x as f32 * 0.5;
    spawn_camera(app, Vec3::new(centre, 10.0, centre));

    // Build a `TerrainData` asset matching the on-disk tiles and
    // surface it as a pre-loaded handle. This skips the
    // `.terrain` TOML loader (covered by other tests) and focuses
    // the sample on the streaming / tile-blob / collider path.
    let terrain_data = TerrainData {
        grid_size: GRID,
        tile_world_size: TILE_WORLD_SIZE,
        height_range: (0.0, 10.0),
        heightmap_resolution: TILE_RESOLUTION,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: TILE_RESOLUTION,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: TILE_PREFIX.to_string(),
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let _ = handle.set_loading();
    handle.set_loaded(terrain_data);

    let terrain_entity = app.world.spawn();
    app.world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: handle,
            grid_size: GRID,
            tile_world_size: TILE_WORLD_SIZE,
            world_origin_xz: Vec2::ZERO,
            streaming_config: StreamingConfig {
                // Wide enough to cover every tile in the demo grid.
                load_distance: 10_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                // Unbounded concurrency — every tile starts loading
                // on the first tick.
                max_concurrent_loads: 0,
                mip_streaming: true,
                auto_save: false,
            },
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    terrain_entity
}

fn spawn_camera(app: &mut App, position: Vec3) {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        Camera3D {
            priority: 0,
            enabled: true,
            render_type: CameraRenderType::Base,
            ..Camera3D::default()
        },
    );
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
}

// ---------------------------------------------------------------------------
// Assertions
// ---------------------------------------------------------------------------

/// Walk the world after N frames and prove the streaming pipeline
/// reached steady state. Returns a `Box<dyn Error>` so the caller
/// can surface a structured message via `FAIL: ...` rather than a
/// panic — the sample's exit code is read by CI.
fn assert_pipeline_reached_steady_state(
    world: &World,
    terrain_entity: Entity,
) -> Result<(), Box<dyn Error>> {
    // 1. Terrain entity present.
    if world.get_component::<Terrain>(terrain_entity).is_none() {
        return Err("Terrain entity missing after frame loop".into());
    }

    // 2. Tile children spawned.
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .ok_or("terrain entity has no Children component (streaming did not spawn tiles)")?;
    let expected_tiles = (GRID.x * GRID.y) as usize;
    if children.len() != expected_tiles {
        return Err(format!(
            "expected {expected_tiles} tile children, got {}",
            children.len()
        )
        .into());
    }

    // 3. Each tile has a real handle (proves load_key was called via
    //    the catalog; the synthetic-handle fallback never resolves).
    for child in &children {
        let tile = world
            .get_component::<TerrainTile>(*child)
            .ok_or("tile child missing TerrainTile component")?;
        if tile.tile_data.is_none() {
            return Err(format!("tile {:?} has no tile_data handle", tile.coord).into());
        }
        if matches!(
            tile.tile_data.as_ref().unwrap().state(),
            HandleState::Failed
        ) {
            let err = tile
                .tile_data
                .as_ref()
                .unwrap()
                .error()
                .map(|e| e.to_string())
                .unwrap_or_else(|| "unknown".to_string());
            return Err(format!("tile {:?} asset entered Failed state: {err}", tile.coord,).into());
        }
    }

    // 4. At least one tile reached `Active`. We summarise the
    //    state distribution either way so flaky failures are easy
    //    to diagnose.
    let (active, loaded, loading, unloaded) = state_counts(world, &children);
    println!(
        "  tile states: Active={active}, Loaded={loaded}, Loading={loading}, Unloaded={unloaded}"
    );
    if active == 0 {
        return Err(format!(
            "no tile reached `Active` state after the frame loop \
             (Active={active}, Loaded={loaded}, Loading={loading}, \
             Unloaded={unloaded}). Increase --frames if your disk is slow."
        )
        .into());
    }

    // 5. At least one tile got a TerrainCollider. The collider
    //    sync system runs *after* streaming in the same phase, so
    //    every Active tile should have one. Logged + counted but
    //    not strictly enforced if Active < expected_tiles (the
    //    deferred-load scenario may leave the last tile collider-less
    //    for a frame).
    let colliders = children
        .iter()
        .filter(|c| world.get_component::<TerrainCollider>(**c).is_some())
        .count();
    println!("  TerrainCollider attached: {colliders}/{expected_tiles}");
    if colliders == 0 {
        return Err(
            "no tile received a TerrainCollider component (collider sync did not run)".into(),
        );
    }
    if colliders < active as usize {
        return Err(format!(
            "expected at least {active} TerrainCollider components (matching Active tiles), \
             got {colliders}"
        )
        .into());
    }

    // 6. Sanity: every Terrain entity in the world is the one we
    //    spawned (catches accidental double-spawn from a
    //    misbehaving plugin).
    let terrain_count = count_components::<Terrain>(world);
    if terrain_count != 1 {
        return Err(format!("expected exactly 1 Terrain entity, found {terrain_count}").into());
    }

    Ok(())
}

fn state_counts(world: &World, children: &[Entity]) -> (u32, u32, u32, u32) {
    let mut active = 0u32;
    let mut loaded = 0u32;
    let mut loading = 0u32;
    let mut unloaded = 0u32;
    for child in children {
        if let Some(tile) = world.get_component::<TerrainTile>(*child) {
            match tile.state {
                TileState::Active => active += 1,
                TileState::Loaded => loaded += 1,
                TileState::Loading => loading += 1,
                TileState::Unloaded => unloaded += 1,
            }
        }
    }
    (active, loaded, loading, unloaded)
}

fn count_components<T: Component>(world: &World) -> usize {
    let tid = ComponentTypeId::of::<T>();
    let mut count = 0usize;
    for table in world.archetypes().tables_iter() {
        if table.has_component(tid) {
            count += table.entities().len();
        }
    }
    count
}
