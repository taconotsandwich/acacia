use acacia_core::engine::ToGlam;
use std::ffi::c_char;
use std::sync::OnceLock;

use acacia_core::Vector3;
use acacia_ffi_abi::Out;
#[cfg(not(target_arch = "wasm32"))]
use acacia_ffi_abi::c_str;
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(not(target_arch = "wasm32"))]
use acacia_scripting_core::report;

use crate::registry;
#[cfg(not(target_arch = "wasm32"))]
use acacia_navigation3d::FilesystemTileSource;
use acacia_navigation3d::{TileRetryPolicy, TileStreamingPolicy};

/// Process-global tokio runtime for the streaming subsystem. Lazily
/// initialized on the first streaming call. Modest 2-thread pool so it
/// does not fight game-engine thread budgets.
fn streaming_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        #[cfg(not(target_arch = "wasm32"))]
        {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("acacia-tile-stream")
                .build()
                .expect("failed to build tokio runtime for tile streaming")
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
/// [`acacia_nav3d_tiled_tick_streaming`] call. Returns `false` on invalid
/// handle or non-finite arguments.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_set_streaming_policy(
    handle: u64,
    anchor_x: f32,
    anchor_y: f32,
    anchor_z: f32,
    radius: f32,
    max_tiles: u32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        set_streaming_policy_impl(
            handle,
            anchor_x,
            anchor_y,
            anchor_z,
            radius,
            max_tiles,
            TileRetryPolicy::default(),
        )
    })
}

/// Install a [`TileStreamingPolicy`] with an explicit retry policy. Mirrors
/// [`acacia_nav3d_tiled_set_streaming_policy`] but exposes the retry fields
/// so host code can opt into exponential-backoff retries on transient
/// [`acacia_navigation3d::TileSource`] failures. Returns `false` on invalid
/// handle, non-finite arguments, or `backoff_multiplier < 1.0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_set_streaming_policy_with_retry(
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
    acacia_ffi_abi::guard(|| {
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
        set_streaming_policy_impl(handle, anchor_x, anchor_y, anchor_z, radius, max_tiles, retry)
    })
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
    if !(anchor_x.is_finite() && anchor_y.is_finite() && anchor_z.is_finite() && radius.is_finite() && radius >= 0.0) {
        set_last_error("streaming policy arguments must be finite and radius >= 0");
        return false;
    }
    let policy = TileStreamingPolicy {
        anchor: Vector3::new(anchor_x, anchor_y, anchor_z).to_glam(),
        prefetch_radius: radius,
        max_loaded_tiles: max_tiles as usize,
        retry_policy: retry,
    };
    registry::set_streaming_policy(handle, policy)
}

/// Install a [`FilesystemTileSource`] on the tiled navmesh `handle` rooted
/// at `tile_dir` (UTF-8 C string). When `name_pattern` is non-null, it sets
/// the filename pattern (e.g. `"tile_{x}_{z}.atil"`); otherwise the default
/// pattern is used. Returns `false` on invalid handle or invalid UTF-8 string.
///
/// # Safety
///
/// `tile_dir` must point to a NUL-terminated UTF-8 string. `name_pattern`,
/// when non-null, must point to a NUL-terminated UTF-8 string.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_tiled_set_filesystem_source(
    handle: u64,
    tile_dir: *const c_char,
    name_pattern: *const c_char,
) -> bool {
    acacia_ffi_abi::guard(|| {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (handle, tile_dir, name_pattern);
            set_last_error("filesystem tile sources are not available on web");
            false
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            if handle == 0 {
                return false;
            }
            // SAFETY: C# passes `tile_dir` as a NUL-terminated UTF-8 string.
            let path = match unsafe { c_str(tile_dir) } {
                Ok(path) => path,
                Err(err) => {
                    report("tile_dir", err);
                    return false;
                }
            };
            let source = if name_pattern.is_null() {
                FilesystemTileSource::new(path)
            } else {
                // SAFETY: C# passes non-null `name_pattern` as a NUL-terminated UTF-8 string.
                let pattern = match unsafe { c_str(name_pattern) } {
                    Ok(pattern) if !pattern.trim().is_empty() => pattern,
                    Ok(_) => {
                        set_last_error("name_pattern must not be empty");
                        return false;
                    }
                    Err(err) => {
                        report("name_pattern", err);
                        return false;
                    }
                };
                FilesystemTileSource::with_pattern(path, pattern)
            };
            registry::set_streaming_source(handle, std::sync::Arc::new(source))
        }
    })
}

/// Drive the streaming subsystem one tick. The counters from
/// [`acacia_navigation3d::StreamingTickResult`] are written into the
/// out-pointer arguments (skipped when null). Returns `false` on invalid
/// handle. A return value of `true` with all counters zero is valid:
/// the policy or source may be absent, or the system may be in steady
/// state.
///
/// `out_excess_in_range` reports how many in-range tiles exceed
/// `max_loaded_tiles`; a non-zero value means the eviction pass cannot get
/// the loaded set under budget without dropping tiles inside the prefetch
/// sphere.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_tick_streaming(
    handle: u64,
    out_loaded: Out<'_, u32>,
    out_unloaded: Out<'_, u32>,
    out_pending: Out<'_, u32>,
    out_failed: Out<'_, u32>,
    out_excess_in_range: Out<'_, u32>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return false;
        }
        let Some(tiled) = registry::tiled(handle) else {
            return false;
        };
        let runtime = streaming_runtime();
        let result = acacia_navigation3d::engine::tiled_tick_streaming(&tiled, runtime.handle());
        for (out, value) in [
            (out_loaded, result.loaded),
            (out_unloaded, result.unloaded),
            (out_pending, result.pending),
            (out_failed, result.failed),
            (out_excess_in_range, result.excess_in_range),
        ] {
            out.write(value);
        }
        true
    })
}
