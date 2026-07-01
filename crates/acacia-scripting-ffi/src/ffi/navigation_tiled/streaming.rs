use std::ffi::c_char;
#[cfg(not(target_arch = "wasm32"))]
use std::ffi::CStr;
use std::sync::OnceLock;

#[cfg(not(target_arch = "wasm32"))]
use acacia_navigation::FilesystemTileSource;
use acacia_navigation::{TileRetryPolicy, TileStreamingPolicy};
use acacia_scripting_core::error_buffer::set_last_error;
use glam::Vec3;

use super::lock_registry;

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
        let source = std::sync::Arc::new(FilesystemTileSource::new(path));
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
