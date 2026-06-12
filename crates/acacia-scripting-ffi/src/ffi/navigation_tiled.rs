//! Minimal FFI for [`acacia_navigation::TiledNavMesh`]. Exposes the small
//! surface needed for a script-side host to drive a tiled navmesh: create a
//! container, stream tile blobs in/out, pathfind across the loaded set, and
//! register the container with the world's [`NavigationWorld`] so spawned
//! [`acacia_navigation::NavMeshAgent`]s pathfind against it.
//!
//! Tiled navmesh instances are tracked in a process-global registry keyed
//! by an opaque `u64` handle so the C# side can hold a single integer
//! reference. The registry uses a [`Mutex`] for thread safety; lookups are
//! short-lived so contention is negligible. Each entry owns an
//! `Arc<TiledNavMeshQuery>` so finds are cheap and lock-free outside the
//! registry boundary.
//!
//! Registration with the engine's [`NavigationWorld`] shares the same
//! `Arc<TiledNavMesh>` as the handle registry, so tile load/unload events
//! on either side are visible to ECS agents without re-registration. The
//! [`TiledNavMesh`] generation counter drives per-agent path invalidation.

use std::collections::HashMap;
use std::ffi::c_char;
#[cfg(not(target_arch = "wasm32"))]
use std::ffi::CStr;
use std::sync::{Arc, Mutex, OnceLock};

use acacia_navigation::tiled::{TiledNavMesh, TiledNavMeshQuery};
#[cfg(not(target_arch = "wasm32"))]
use acacia_navigation::FilesystemTileSource;
use acacia_navigation::{NavigationWorld, TileCoord, TileRetryPolicy, TileStreamingPolicy};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::FfiVec3;
use glam::Vec3;

/// Status codes mirror the existing navigation FFI conventions.
const ERROR_INVALID_ARG: i32 = -2;
const ERROR_INVALID_HANDLE: i32 = -4;
const TRUNCATED: i32 = -1;
const FFI_FALSE: u8 = 0;
const FFI_TRUE: u8 = 1;
const FFI_ERROR: u8 = 255;

fn ffi_bool(value: bool) -> u8 {
    if value {
        FFI_TRUE
    } else {
        FFI_FALSE
    }
}

struct TiledEntry {
    /// The owning tiled navmesh. Tile load/unload mutations go through
    /// [`TiledNavMesh`]'s interior locks; the `Arc` is stable across the
    /// lifetime of the registry entry so other holders (e.g.
    /// [`acacia_navigation::NavigationWorld::tiled_navmeshes`]) sharing the
    /// same `Arc` observe every mutation in place.
    tiled: Arc<TiledNavMesh>,
    /// Cached query engine over `tiled`. Reused across find_path calls; the
    /// `Arc<TiledNavMesh>` it carries is the same one as the entry's, so
    /// tile-set updates take effect for the query without recreating it.
    query: Arc<TiledNavMeshQuery>,
}

struct TiledRegistry {
    next_id: u64,
    entries: HashMap<u64, TiledEntry>,
}

impl TiledRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }
}

fn registry() -> &'static Mutex<TiledRegistry> {
    static REG: OnceLock<Mutex<TiledRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(TiledRegistry::new()))
}

fn lock_registry() -> std::sync::MutexGuard<'static, TiledRegistry> {
    match registry().lock() {
        Ok(g) => g,
        Err(poison) => poison.into_inner(),
    }
}

fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Allocate a new tiled navmesh and return its opaque handle. Returns 0 if
/// `tile_size` is not strictly positive.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_create(tile_size: f32, agent_type_id: u32) -> u64 {
    if !(tile_size > 0.0) {
        set_last_error("tile_size must be > 0");
        return 0;
    }
    let tiled = TiledNavMesh::new(tile_size, agent_type_id);
    let arc = Arc::new(tiled);
    let query = Arc::new(TiledNavMeshQuery::new(arc.clone()));
    let mut reg = lock_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, TiledEntry { tiled: arc, query });
    id
}

/// Release the tiled navmesh identified by `handle`. No-op when the handle
/// is invalid.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_destroy(handle: u64) {
    if handle == 0 {
        return;
    }
    let mut reg = lock_registry();
    reg.entries.remove(&handle);
}

/// Load an ATIL-encoded tile blob into the tiled navmesh `handle`. The tile
/// coordinate is taken from the blob. Returns the tile's x coord on success
/// or a negative status code on error (the z coord is recovered by the
/// caller via a separate API if needed; v1 keeps the surface minimal).
///
/// # Safety
///
/// `bytes` must point to `len` readable bytes (or null when `len == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_load_tile_from_bytes(
    handle: u64,
    bytes: *const u8,
    len: u32,
) -> i32 {
    if handle == 0 || bytes.is_null() || len == 0 {
        return ERROR_INVALID_ARG;
    }
    let slice = unsafe { std::slice::from_raw_parts(bytes, len as usize) };
    let reg = lock_registry();
    let entry = match reg.entries.get(&handle) {
        Some(e) => e,
        None => return ERROR_INVALID_HANDLE,
    };
    // Mutate the shared TiledNavMesh in place via its interior lock. The
    // generation counter advances on success, so every observer holding the
    // same `Arc<TiledNavMesh>` (e.g. NavigationWorld::tiled_navmeshes) sees
    // the new tile set on the next read.
    let coord = match entry.tiled.load_tile_from_bytes(slice) {
        Ok(c) => c,
        Err(_) => {
            set_last_error("failed to decode tile blob");
            return ERROR_INVALID_ARG;
        }
    };
    coord.x
}

/// Unload the tile at `(x, z)` from the tiled navmesh. Returns 1 if the tile
/// was loaded and is now removed, 0 if it was not present, and 255 if the
/// handle is invalid.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_unload_tile(handle: u64, x: i32, z: i32) -> u8 {
    if handle == 0 {
        set_last_error("tiled navmesh handle must not be zero");
        return FFI_ERROR;
    }
    let reg = lock_registry();
    let entry = match reg.entries.get(&handle) {
        Some(e) => e,
        None => {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        }
    };
    ffi_bool(entry.tiled.unload_tile(TileCoord::new(x, z)))
}

/// Compute a cross-tile path. Mirrors the contract of
/// [`crate::ffi::navigation::acacia_nav_find_path`]: returns the number of
/// waypoints written, [`TRUNCATED`] when the buffer is too small (the slot
/// out_count is still set to the full waypoint count), or a negative status
/// code on error.
///
/// # Safety
///
/// `out_waypoints` may be null when `out_capacity == 0`; otherwise must be
/// valid for `out_capacity` `FfiVec3` elements. Other out-pointers may be
/// null (skipped).
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_find_path(
    handle: u64,
    start: FfiVec3,
    goal: FfiVec3,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
    if handle == 0 {
        return ERROR_INVALID_HANDLE;
    }
    let query = {
        let reg = lock_registry();
        match reg.entries.get(&handle) {
            Some(e) => e.query.clone(),
            None => return ERROR_INVALID_HANDLE,
        }
    };
    let path = query.find_path(vec3_from_ffi(start), vec3_from_ffi(goal));
    let waypoints = path.waypoints();
    let total = waypoints.len() as u32;
    let writeable = total.min(out_capacity);
    if !out_waypoints.is_null() && writeable > 0 {
        for (i, w) in waypoints.iter().take(writeable as usize).enumerate() {
            unsafe {
                *out_waypoints.add(i) = FfiVec3 {
                    x: w.x,
                    y: w.y,
                    z: w.z,
                };
            }
        }
    }
    if !out_count.is_null() {
        unsafe { *out_count = total };
    }
    if !out_is_complete.is_null() {
        unsafe { *out_is_complete = path.is_complete() as u8 };
    }
    if !out_total_length.is_null() {
        unsafe { *out_total_length = path.total_length() };
    }
    if total > out_capacity {
        TRUNCATED
    } else {
        writeable as i32
    }
}

/// Register the tiled navmesh identified by `handle` with the world's
/// [`NavigationWorld`] so spawned [`acacia_navigation::NavMeshAgent`]s of
/// `agent_type_id` pathfind against it. The handle registry and the
/// navigation world share the same `Arc<TiledNavMesh>`, so tile load/unload
/// events made through the FFI are visible to ECS agents on the next tick.
///
/// Returns `true` on success, `false` if the handle is invalid or no
/// `NavigationWorld` resource is available in the world.
#[no_mangle]
pub extern "C" fn acacia_nav_world_register_tiled(agent_type_id: u32, tiled_handle: u64) -> u8 {
    if tiled_handle == 0 {
        set_last_error("tiled_handle must not be zero");
        return FFI_ERROR;
    }
    let tiled = {
        let reg = lock_registry();
        match reg.entries.get(&tiled_handle) {
            Some(e) => e.tiled.clone(),
            None => {
                set_last_error("tiled navmesh handle not found in registry");
                return FFI_ERROR;
            }
        }
    };
    match with_world_mut(|world| match world.get_resource_mut::<NavigationWorld>() {
        Some(nav) => {
            nav.register_tiled_navmesh(agent_type_id, tiled);
            FFI_TRUE
        }
        None => {
            set_last_error("NavigationWorld resource not found");
            FFI_ERROR
        }
    }) {
        Some(ok) => ok,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Unregister the tiled navmesh previously registered for `agent_type_id`
/// via [`acacia_nav_world_register_tiled`]. Returns `true` if an entry was
/// removed, `false` if no tiled navmesh was registered for that agent type
/// or no `NavigationWorld` is available.
#[no_mangle]
pub extern "C" fn acacia_nav_world_unregister_tiled(agent_type_id: u32) -> u8 {
    match with_world_mut(|world| match world.get_resource_mut::<NavigationWorld>() {
        Some(nav) => ffi_bool(nav.unregister_tiled_navmesh(agent_type_id).is_some()),
        None => {
            set_last_error("NavigationWorld resource not found");
            FFI_ERROR
        }
    }) {
        Some(removed) => removed,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Tile width/height in cells used by the test-grid bake helper. Picked to
/// match the tile_size of 10.0 below (one cell per world unit) so the parent
/// grid below maps cleanly to integer tile coordinates.
const TEST_GRID_TILE_CELLS: usize = 10;
/// Tile_size argument the test-grid bake helper expects callers to pass to
/// [`acacia_tiled_nav_create`]. Hard-coded so the parent grid below covers
/// the full coordinate range without overflow.
const TEST_GRID_TILE_SIZE: f32 = 10.0;
/// Number of tile slots along each axis covered by the parent grid the bake
/// helper carves up. Picked to comfortably cover the cross-tile and
/// buffer-doubling integration scenarios.
const TEST_GRID_TILE_SPAN: usize = 8;

/// Build a single walkable grid tile at `(x, z)` (tile coordinates),
/// serialize it to ATIL bytes, and return a leaked-Box `(ptr, len)` pair.
/// Tiles are carved out of a shared parent grid spanning
/// `[0, TEST_GRID_TILE_SPAN)` along both axes, so any two adjacent tiles
/// produced by this helper agree on their shared-edge portal records.
///
/// Used by the C# test suite as a fixture-generation helper. Caller MUST
/// free the returned pointer with [`acacia_tiled_nav_free_test_bytes`].
/// Returns `null` (and leaves `out_len` at 0) when `(x, z)` lies outside the
/// supported range.
///
/// # Safety
///
/// `out_len` must be a valid writable `*mut u32` (caller-allocated).
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_bake_test_grid_tile(
    x: i32,
    z: i32,
    out_len: *mut u32,
) -> *mut u8 {
    use acacia_navigation::tiled::{write_tile, NavMeshTile, TileCoord};

    if !out_len.is_null() {
        unsafe { *out_len = 0 };
    }
    if x < 0 || z < 0 || x as usize >= TEST_GRID_TILE_SPAN || z as usize >= TEST_GRID_TILE_SPAN {
        set_last_error("test grid tile coord out of range");
        return std::ptr::null_mut();
    }

    let mesh = build_test_grid_navmesh();
    let tile = NavMeshTile::from_navmesh(&mesh, TileCoord::new(x, z), TEST_GRID_TILE_SIZE);
    let bytes = write_tile(&tile);

    let len = bytes.len() as u32;
    let boxed: Box<[u8]> = bytes.into_boxed_slice();
    let ptr = Box::into_raw(boxed) as *mut u8;
    if !out_len.is_null() {
        unsafe { *out_len = len };
    }
    ptr
}

fn build_test_grid_navmesh() -> acacia_navigation::navmesh::NavMesh {
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation::bvh::NavBvh;
    use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};

    let total_cells = TEST_GRID_TILE_SPAN * TEST_GRID_TILE_CELLS;
    let mut vertices: Vec<Vec3> = Vec::with_capacity((total_cells + 1) * (total_cells + 1));
    for gz in 0..=total_cells {
        for gx in 0..=total_cells {
            vertices.push(Vec3::new(gx as f32, 0.0, gz as f32));
        }
    }
    let stride = total_cells + 1;
    let vidx = |x: usize, z: usize| -> u32 { (z * stride + x) as u32 };
    let mut polys: Vec<NavMeshPolygon> = Vec::with_capacity(total_cells * total_cells);
    let mut areas: Vec<u8> = Vec::with_capacity(total_cells * total_cells);
    let pidx = |x: usize, z: usize| -> u32 { (z * total_cells + x) as u32 };
    for gz in 0..total_cells {
        for gx in 0..total_cells {
            let mut vi = [NavMeshPolygon::SENTINEL; 6];
            vi[0] = vidx(gx, gz);
            vi[1] = vidx(gx + 1, gz);
            vi[2] = vidx(gx + 1, gz + 1);
            vi[3] = vidx(gx, gz + 1);
            let mut ns = [NavMeshPolygon::SENTINEL; 6];
            ns[0] = if gz > 0 {
                pidx(gx, gz - 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[1] = if gx + 1 < total_cells {
                pidx(gx + 1, gz)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[2] = if gz + 1 < total_cells {
                pidx(gx, gz + 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[3] = if gx > 0 {
                pidx(gx - 1, gz)
            } else {
                NavMeshPolygon::SENTINEL
            };
            polys.push(NavMeshPolygon {
                vertex_indices: vi,
                neighbors: ns,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
            areas.push(AREA_WALKABLE);
        }
    }
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh::new(0);
    mesh.set_for_test(vertices, polys, areas, bvh);
    mesh
}

/// Free a buffer returned by [`acacia_tiled_nav_bake_test_grid_tile`].
///
/// # Safety
///
/// `ptr` must be the exact pointer returned by the bake helper and `len` the
/// exact length reported. Passing anything else is undefined behavior.
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_free_test_bytes(ptr: *mut u8, len: u32) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let slice = std::slice::from_raw_parts_mut(ptr, len as usize);
    drop(Box::from_raw(slice as *mut [u8]));
}

// ---------------------------------------------------------------------------
// Host-process test fixtures: install a transient world + NavigationWorld so
// the C# integration suite can exercise NavigationWorld-bound FFI paths
// (notably `acacia_nav_world_register_tiled`) without spinning up the full
// engine. The pair of functions below leak a `Box<World>` and pin the
// thread-local script world pointer at it; the destroy call clears the
// pointer and frees the leaked world. Tests must call both, and never share
// the same handle across threads.
// ---------------------------------------------------------------------------

/// Allocate a fresh `World`, populate it with a default `NavigationWorld`
/// resource, install it on the script thread-local world pointer, and return
/// the leaked pointer as an opaque handle. Returns zero if a world is
/// already pinned on this thread.
///
/// Intended only for cross-process test fixtures (the C# host-process
/// integration suite). Production callers route through
/// [`acacia_scripting_core::ffi::world_ptr::enter_world_ptr`] instead.
#[no_mangle]
pub extern "C" fn acacia_test_world_install() -> u64 {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::set_world_ptr;

    let mut world = Box::new(World::new());
    world.insert_resource(NavigationWorld::new());
    let ptr = Box::into_raw(world);
    if !set_world_ptr(ptr) {
        // Another world is already pinned; release the freshly allocated
        // one and surface zero so callers can detect the conflict.
        unsafe {
            drop(Box::from_raw(ptr));
        }
        set_last_error("script world pointer already set");
        return 0;
    }
    ptr as u64
}

/// Tear down a world previously installed via
/// [`acacia_test_world_install`]. Clears the thread-local world pointer and
/// frees the leaked `Box<World>`. Returns `false` if `handle` is zero, does
/// not match the currently-pinned world, or no world is currently pinned.
///
/// # Safety
///
/// `handle` must be the value returned by [`acacia_test_world_install`] on
/// the same thread, or zero (in which case the call is a no-op).
#[no_mangle]
pub unsafe extern "C" fn acacia_test_world_uninstall(handle: u64) -> bool {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::clear_world_ptr;

    if handle == 0 {
        return false;
    }
    if !clear_world_ptr() {
        return false;
    }
    let ptr = handle as *mut World;
    unsafe {
        drop(Box::from_raw(ptr));
    }
    true
}

// ---------------------------------------------------------------------------
// Async tile streaming (LRU + distance-based prefetch).
// ---------------------------------------------------------------------------

/// Process-global tokio runtime for the streaming subsystem. Lazily
/// initialized on the first streaming call. Modest 2-thread pool so it
/// does not fight game-engine thread budgets.
fn streaming_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        #[cfg(not(target_arch = "wasm32"))]
        {
            return tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("acacia-tile-stream")
                .build()
                .expect("failed to build tokio runtime for tile streaming");
        }
        #[cfg(target_arch = "wasm32")]
        {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to build tokio runtime for tile streaming")
        }
    })
}

/// Install a [`TileStreamingPolicy`] on the tiled navmesh `handle` with
/// default retry behaviour. The policy is consulted on each
/// [`acacia_tiled_nav_tick_streaming`] call. Returns `false` on invalid
/// handle or non-finite arguments.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_set_streaming_policy(
    handle: u64,
    anchor_x: f32,
    anchor_y: f32,
    anchor_z: f32,
    radius: f32,
    max_tiles: u32,
) -> bool {
    set_streaming_policy_impl(
        handle,
        anchor_x,
        anchor_y,
        anchor_z,
        radius,
        max_tiles,
        TileRetryPolicy::default(),
    )
}

/// Install a [`TileStreamingPolicy`] with an explicit retry policy. Mirrors
/// [`acacia_tiled_nav_set_streaming_policy`] but exposes the retry fields
/// so host code can opt into exponential-backoff retries on transient
/// [`acacia_navigation::TileSource`] failures. Returns `false` on invalid
/// handle, non-finite arguments, or `backoff_multiplier < 1.0`.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_set_streaming_policy_with_retry(
    handle: u64,
    anchor_x: f32,
    anchor_y: f32,
    anchor_z: f32,
    radius: f32,
    max_tiles: u32,
    max_retries: u32,
    initial_backoff_ms: u32,
    backoff_multiplier: f32,
    max_backoff_ms: u32,
) -> bool {
    if !(backoff_multiplier.is_finite() && backoff_multiplier >= 1.0) {
        set_last_error("backoff_multiplier must be finite and >= 1.0");
        return false;
    }
    let retry = TileRetryPolicy {
        max_retries,
        initial_backoff_ms,
        backoff_multiplier,
        max_backoff_ms,
    };
    set_streaming_policy_impl(
        handle, anchor_x, anchor_y, anchor_z, radius, max_tiles, retry,
    )
}

fn set_streaming_policy_impl(
    handle: u64,
    anchor_x: f32,
    anchor_y: f32,
    anchor_z: f32,
    radius: f32,
    max_tiles: u32,
    retry: TileRetryPolicy,
) -> bool {
    if handle == 0 {
        return false;
    }
    if !(anchor_x.is_finite()
        && anchor_y.is_finite()
        && anchor_z.is_finite()
        && radius.is_finite()
        && radius >= 0.0)
    {
        set_last_error("streaming policy arguments must be finite and radius >= 0");
        return false;
    }
    let reg = lock_registry();
    let entry = match reg.entries.get(&handle) {
        Some(e) => e,
        None => return false,
    };
    let policy = TileStreamingPolicy {
        anchor: Vec3::new(anchor_x, anchor_y, anchor_z),
        prefetch_radius: radius,
        max_loaded_tiles: max_tiles as usize,
        retry_policy: retry,
    };
    entry.tiled.set_streaming_policy(policy);
    true
}

/// Install a [`FilesystemTileSource`] on the tiled navmesh `handle` rooted
/// at `tile_dir` (UTF-8 C string). Tiles are looked up as
/// `tile_dir/tile_<x>_<z>.atil`. Returns `false` on invalid handle or
/// invalid UTF-8 path.
///
/// # Safety
///
/// `tile_dir` must point to a NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_set_filesystem_source(
    handle: u64,
    tile_dir: *const c_char,
) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = handle;
        let _ = tile_dir;
        set_last_error("filesystem tile sources are not available on web");
        return false;
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if handle == 0 || tile_dir.is_null() {
            return false;
        }
        let cstr = unsafe { CStr::from_ptr(tile_dir) };
        let path = match cstr.to_str() {
            Ok(s) => s,
            Err(_) => {
                set_last_error("tile_dir must be valid UTF-8");
                return false;
            }
        };
        let reg = lock_registry();
        let entry = match reg.entries.get(&handle) {
            Some(e) => e,
            None => return false,
        };
        let source = Arc::new(FilesystemTileSource::new(path));
        entry.tiled.set_streaming_source(source);
        true
    }
}

/// Drive the streaming subsystem one tick. The counters from
/// [`acacia_navigation::StreamingTickResult`] are written into the
/// out-pointer arguments (skipped when null). Returns `false` on invalid
/// handle. A return value of `true` with all counters zero is valid:
/// the policy or source may be absent, or the system may be in steady
/// state.
///
/// `out_excess_in_range` reports how many in-range tiles exceed
/// `max_loaded_tiles`; a non-zero value means the eviction pass cannot get
/// the loaded set under budget without dropping tiles inside the prefetch
/// sphere.
///
/// # Safety
///
/// All out-pointers may be null; non-null pointers must reference a
/// caller-owned writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_tick_streaming(
    handle: u64,
    out_loaded: *mut u32,
    out_unloaded: *mut u32,
    out_pending: *mut u32,
    out_failed: *mut u32,
    out_excess_in_range: *mut u32,
) -> bool {
    if handle == 0 {
        return false;
    }
    let tiled = {
        let reg = lock_registry();
        match reg.entries.get(&handle) {
            Some(e) => e.tiled.clone(),
            None => return false,
        }
    };
    let runtime = streaming_runtime();
    let result = tiled.tick_streaming(runtime.handle());
    if !out_loaded.is_null() {
        unsafe { *out_loaded = result.loaded };
    }
    if !out_unloaded.is_null() {
        unsafe { *out_unloaded = result.unloaded };
    }
    if !out_pending.is_null() {
        unsafe { *out_pending = result.pending };
    }
    if !out_failed.is_null() {
        unsafe { *out_failed = result.failed };
    }
    if !out_excess_in_range.is_null() {
        unsafe { *out_excess_in_range = result.excess_in_range };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_returns_nonzero_handle() {
        let h = acacia_tiled_nav_create(10.0, 0);
        assert_ne!(h, 0);
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn create_rejects_bad_tile_size() {
        let h = acacia_tiled_nav_create(0.0, 0);
        assert_eq!(h, 0);
        let h = acacia_tiled_nav_create(-1.0, 0);
        assert_eq!(h, 0);
    }

    #[test]
    fn destroy_invalid_handle_is_noop() {
        acacia_tiled_nav_destroy(0);
        acacia_tiled_nav_destroy(u64::MAX);
    }

    #[test]
    fn unload_missing_tile_returns_false() {
        let h = acacia_tiled_nav_create(10.0, 0);
        let removed = acacia_tiled_nav_unload_tile(h, 7, 7);
        assert_eq!(removed, FFI_FALSE);
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn find_path_returns_error_for_invalid_handle() {
        unsafe {
            let zero = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let rc = acacia_tiled_nav_find_path(
                0,
                zero,
                zero,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            assert_eq!(rc, ERROR_INVALID_HANDLE);
        }
    }

    /// End-to-end smoke test: build a small grid mesh, split into one tile,
    /// serialize, load via the FFI bytes path, then pathfind.
    #[test]
    fn load_then_find_path_via_ffi() {
        use acacia_navigation::area::AREA_WALKABLE;
        use acacia_navigation::bvh::NavBvh;
        use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
        use acacia_navigation::tiled::{write_tile, NavMeshTile, TileCoord};

        // Build a single 10x10 grid mesh as one tile.
        let mut vertices: Vec<glam::Vec3> = Vec::new();
        for z in 0..=10 {
            for x in 0..=10 {
                vertices.push(glam::Vec3::new(x as f32, 0.0, z as f32));
            }
        }
        let vidx = |x: usize, z: usize| -> u32 { (z * 11 + x) as u32 };
        let mut polys: Vec<NavMeshPolygon> = Vec::new();
        let mut areas: Vec<u8> = Vec::new();
        let pidx = |x: usize, z: usize| -> u32 { (z * 10 + x) as u32 };
        for z in 0..10 {
            for x in 0..10 {
                let mut vi = [NavMeshPolygon::SENTINEL; 6];
                vi[0] = vidx(x, z);
                vi[1] = vidx(x + 1, z);
                vi[2] = vidx(x + 1, z + 1);
                vi[3] = vidx(x, z + 1);
                let mut ns = [NavMeshPolygon::SENTINEL; 6];
                ns[0] = if z > 0 {
                    pidx(x, z - 1)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                ns[1] = if x < 9 {
                    pidx(x + 1, z)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                ns[2] = if z < 9 {
                    pidx(x, z + 1)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                ns[3] = if x > 0 {
                    pidx(x - 1, z)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                polys.push(NavMeshPolygon {
                    vertex_indices: vi,
                    neighbors: ns,
                    vertex_count: 4,
                    area: AREA_WALKABLE,
                });
                areas.push(AREA_WALKABLE);
            }
        }
        let bvh = NavBvh::build(&polys, &vertices);
        let mut mesh = NavMesh::new(0);
        mesh.set_for_test(vertices, polys, areas, bvh);
        let tile = NavMeshTile::from_navmesh(&mesh, TileCoord::new(0, 0), 10.0);
        let bytes = write_tile(&tile);

        let h = acacia_tiled_nav_create(10.0, 0);
        assert_ne!(h, 0);
        let rc =
            unsafe { acacia_tiled_nav_load_tile_from_bytes(h, bytes.as_ptr(), bytes.len() as u32) };
        assert!(rc >= 0, "load failed: {}", rc);

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 8];
        let mut count: u32 = 0;
        let mut complete: u8 = 0;
        let mut length: f32 = 0.0;
        let written = unsafe {
            acacia_tiled_nav_find_path(
                h,
                FfiVec3 {
                    x: 1.5,
                    y: 0.0,
                    z: 1.5,
                },
                FfiVec3 {
                    x: 8.5,
                    y: 0.0,
                    z: 8.5,
                },
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                &mut count,
                &mut complete,
                &mut length,
            )
        };
        assert!(written > 0, "path was empty (rc={})", written);
        assert!(complete == 1);
        assert!(length > 0.0);

        let unloaded = acacia_tiled_nav_unload_tile(h, 0, 0);
        assert_eq!(unloaded, FFI_TRUE);
        acacia_tiled_nav_destroy(h);
    }

    /// Round-trip the test bake helper: it must return a non-empty buffer
    /// that decodes back into the tiled navmesh.
    #[test]
    fn bake_test_grid_tile_loads_into_tiled_nav() {
        unsafe {
            let mut len: u32 = 0;
            let ptr = acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut len);
            assert!(!ptr.is_null());
            assert!(len > 0);

            let h = acacia_tiled_nav_create(10.0, 0);
            assert_ne!(h, 0);
            let rc = acacia_tiled_nav_load_tile_from_bytes(h, ptr, len);
            assert!(rc >= 0, "load failed: {}", rc);

            // Cleanup
            acacia_tiled_nav_destroy(h);
            acacia_tiled_nav_free_test_bytes(ptr, len);
        }
    }

    /// Two adjacent tiles produced by the bake helper must support a path
    /// that crosses the tile boundary.
    #[test]
    fn bake_test_grid_tile_supports_cross_tile_path() {
        unsafe {
            let mut len0: u32 = 0;
            let p0 = acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut len0);
            let mut len1: u32 = 0;
            let p1 = acacia_tiled_nav_bake_test_grid_tile(1, 0, &mut len1);
            assert!(!p0.is_null() && !p1.is_null());

            let h = acacia_tiled_nav_create(10.0, 0);
            assert!(acacia_tiled_nav_load_tile_from_bytes(h, p0, len0) >= 0);
            assert!(acacia_tiled_nav_load_tile_from_bytes(h, p1, len1) >= 0);

            let mut waypoints = [FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }; 64];
            let mut count: u32 = 0;
            let mut complete: u8 = 0;
            let mut length: f32 = 0.0;
            let rc = acacia_tiled_nav_find_path(
                h,
                FfiVec3 {
                    x: 1.5,
                    y: 0.0,
                    z: 5.0,
                },
                FfiVec3 {
                    x: 18.5,
                    y: 0.0,
                    z: 5.0,
                },
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                &mut count,
                &mut complete,
                &mut length,
            );
            assert!(rc > 0, "cross-tile path failed: rc={}", rc);
            assert_eq!(complete, 1);
            assert!(length > 10.0);

            acacia_tiled_nav_destroy(h);
            acacia_tiled_nav_free_test_bytes(p0, len0);
            acacia_tiled_nav_free_test_bytes(p1, len1);
        }
    }

    #[test]
    fn free_test_bytes_handles_null_and_zero_safely() {
        unsafe {
            acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 0);
            acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 42);
        }
    }

    #[test]
    fn nav_world_register_rejects_zero_handle() {
        // Calling without a world pointer also fails, but we expect the
        // handle-zero check to short-circuit before the world lookup.
        assert_eq!(acacia_nav_world_register_tiled(0, 0), FFI_ERROR);
    }

    #[test]
    fn nav_world_unregister_without_world_returns_false() {
        use acacia_scripting_core::ffi::world_ptr::clear_world_ptr;
        clear_world_ptr();
        assert_eq!(acacia_nav_world_unregister_tiled(42), FFI_ERROR);
    }

    /// End-to-end smoke: create a tiled mesh through the FFI, register it
    /// with a NavigationWorld backed by the FFI world pointer, then verify
    /// the registration round-trips and unregister removes it.
    #[test]
    fn nav_world_register_unregister_round_trip() {
        use acacia_ecs::world::World;
        use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

        let h = acacia_tiled_nav_create(10.0, 0);
        assert_ne!(h, 0);

        let mut world = World::new();
        world.insert_resource(NavigationWorld::new());
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_nav_world_register_tiled(0, h), FFI_TRUE);
        {
            let nav = world.get_resource::<NavigationWorld>().unwrap();
            assert!(
                nav.tiled_navmesh(0).is_some(),
                "register call must populate NavigationWorld::tiled_navmeshes"
            );
        }
        // Re-registration under the same id overwrites and still returns true.
        assert_eq!(acacia_nav_world_register_tiled(0, h), FFI_TRUE);
        // Unregistering returns true once.
        assert_eq!(acacia_nav_world_unregister_tiled(0), FFI_TRUE);
        // Second unregister is a no-op (no entry to remove).
        assert_eq!(acacia_nav_world_unregister_tiled(0), FFI_FALSE);

        clear_world_ptr();
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn nav_world_register_rejects_unknown_handle() {
        use acacia_ecs::world::World;
        use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

        let mut world = World::new();
        world.insert_resource(NavigationWorld::new());
        set_world_ptr(&mut world as *mut World);

        // Handle u64::MAX is almost certainly not in the registry.
        assert_eq!(acacia_nav_world_register_tiled(0, u64::MAX), FFI_ERROR);

        clear_world_ptr();
    }

    // -----------------------------------------------------------------
    // Streaming FFI exports.
    // -----------------------------------------------------------------

    #[test]
    fn set_streaming_policy_rejects_invalid_handle() {
        assert!(!acacia_tiled_nav_set_streaming_policy(
            0, 0.0, 0.0, 0.0, 5.0, 4
        ));
        assert!(!acacia_tiled_nav_set_streaming_policy(
            u64::MAX,
            0.0,
            0.0,
            0.0,
            5.0,
            4
        ));
    }

    #[test]
    fn set_streaming_policy_rejects_non_finite_args() {
        let h = acacia_tiled_nav_create(10.0, 0);
        assert!(!acacia_tiled_nav_set_streaming_policy(
            h,
            f32::NAN,
            0.0,
            0.0,
            5.0,
            4
        ));
        assert!(!acacia_tiled_nav_set_streaming_policy(
            h, 0.0, 0.0, 0.0, -1.0, 4
        ));
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn set_streaming_policy_accepts_valid_args() {
        let h = acacia_tiled_nav_create(10.0, 0);
        assert!(acacia_tiled_nav_set_streaming_policy(
            h, 0.0, 0.0, 0.0, 5.0, 4
        ));
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn set_filesystem_source_round_trip() {
        use std::ffi::CString;

        let dir = std::env::temp_dir();
        let path = CString::new(dir.to_string_lossy().as_bytes()).unwrap();
        let h = acacia_tiled_nav_create(10.0, 0);
        unsafe {
            assert!(acacia_tiled_nav_set_filesystem_source(h, path.as_ptr()));
            // Invalid handle returns false.
            assert!(!acacia_tiled_nav_set_filesystem_source(0, path.as_ptr()));
            // Null path returns false.
            assert!(!acacia_tiled_nav_set_filesystem_source(h, std::ptr::null()));
        }
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn tick_streaming_reports_zeros_without_policy() {
        let h = acacia_tiled_nav_create(10.0, 0);
        unsafe {
            let mut loaded: u32 = 99;
            let mut unloaded: u32 = 99;
            let mut pending: u32 = 99;
            let mut failed: u32 = 99;
            let mut excess_in_range: u32 = 99;
            assert!(acacia_tiled_nav_tick_streaming(
                h,
                &mut loaded,
                &mut unloaded,
                &mut pending,
                &mut failed,
                &mut excess_in_range,
            ));
            assert_eq!(loaded, 0);
            assert_eq!(unloaded, 0);
            assert_eq!(pending, 0);
            assert_eq!(failed, 0);
            assert_eq!(excess_in_range, 0);
        }
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn tick_streaming_rejects_invalid_handle() {
        unsafe {
            assert!(!acacia_tiled_nav_tick_streaming(
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ));
        }
    }

    /// End-to-end FFI smoke: write a real ATIL tile to a tempdir, point a
    /// FilesystemTileSource at it, drive `tick_streaming` until the tile
    /// loads.
    #[test]
    fn tick_streaming_loads_tile_via_filesystem_source() {
        use std::ffi::CString;

        // Reuse the test helper that mints an ATIL blob for tile (0, 0).
        let mut byte_len: u32 = 0;
        let ptr = unsafe { acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut byte_len) };
        assert!(!ptr.is_null() && byte_len > 0);
        let bytes: Vec<u8> = unsafe { std::slice::from_raw_parts(ptr, byte_len as usize).to_vec() };
        unsafe { acacia_tiled_nav_free_test_bytes(ptr, byte_len) };

        let dir = tempfile::tempdir().expect("tempdir");
        let tile_path = dir.path().join("tile_0_0.atil");
        std::fs::write(&tile_path, &bytes).expect("write tile bytes");

        let dir_cstr = CString::new(dir.path().to_string_lossy().as_bytes()).unwrap();
        let h = acacia_tiled_nav_create(10.0, 0);
        assert_ne!(h, 0);
        unsafe {
            assert!(acacia_tiled_nav_set_filesystem_source(h, dir_cstr.as_ptr()));
        }
        // Anchor inside tile (0, 0).
        assert!(acacia_tiled_nav_set_streaming_policy(
            h, 5.0, 0.0, 5.0, 2.0, 16
        ));

        // Tick until at least one tile loads, with a modest timeout.
        let mut total_loaded = 0_u32;
        for _ in 0..50 {
            let mut loaded: u32 = 0;
            let mut unloaded: u32 = 0;
            let mut pending: u32 = 0;
            let mut failed: u32 = 0;
            let mut excess_in_range: u32 = 0;
            unsafe {
                assert!(acacia_tiled_nav_tick_streaming(
                    h,
                    &mut loaded,
                    &mut unloaded,
                    &mut pending,
                    &mut failed,
                    &mut excess_in_range,
                ));
            }
            total_loaded += loaded;
            if pending == 0 && total_loaded > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            total_loaded >= 1,
            "expected the central tile to load, got total_loaded={}",
            total_loaded
        );
        acacia_tiled_nav_destroy(h);
    }
}
