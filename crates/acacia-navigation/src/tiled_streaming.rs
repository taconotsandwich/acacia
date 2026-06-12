//! Async tile streaming for [`crate::tiled::TiledNavMesh`].
//!
//! Layers a streaming subsystem on top of the synchronous tile load/unload
//! surface in [`crate::tiled`]: callers describe a target region with a
//! [`TileStreamingPolicy`] (anchor position, prefetch radius, max loaded
//! count) and a bytes-source [`TileSource`], and each call to
//! [`crate::tiled::TiledNavMesh::tick_streaming`] does the bookkeeping --
//! spawn async loads for in-range tiles that are not yet loaded, drain
//! completed loads, and evict least-recently-used tiles beyond budget
//! (excluding tiles inside the current prefetch sphere).
//!
//! ## Trait shape
//!
//! [`TileSource`] returns a `Pin<Box<dyn Future>>` rather than using
//! `async fn` so the trait stays object-safe (we share a single
//! `Arc<dyn TileSource>` across the engine, FFI, and tests). The shape is
//! a sliver more verbose at the call-site than `async_trait`, but pulls in
//! no extra crate dependency.
//!
//! ## Time
//!
//! LRU ordering uses a monotonic `u64` counter on the navmesh's streaming
//! state -- not [`std::time::Instant`] -- so ordering is independent of
//! clock behavior and free of platform-specific monotonicity quirks. Retry
//! scheduling does use [`std::time::Instant`], but only as a "ready yet?"
//! gate against `now()`, not as a sort key. The pending-to-loaded drain
//! loop uses `try_recv` (non-blocking) so a single `tick_streaming` call
//! returns promptly even when work is still in flight.

use std::error::Error;
use std::fmt;
use std::future::Future;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::pin::Pin;

use glam::Vec3;

use crate::tiled::TileCoord;

/// Boxed future returned by [`TileSource::load_tile_bytes`]. The pinned, sized
/// shape is what makes the trait object-safe.
pub type TileLoadFuture =
    Pin<Box<dyn Future<Output = Result<Vec<u8>, TileSourceError>> + Send + 'static>>;

/// Read-only source of ATIL tile blob bytes. The engine, FFI, and the
/// streaming policy all reference the source via `Arc<dyn TileSource>`, so
/// the trait is object-safe (no generic methods, no `async fn`). Use
/// `FilesystemTileSource` for the on-disk default on native targets, or
/// implement this trait against a pak/archive store.
///
/// The future must be `Send` so the source can be driven from any tokio
/// worker thread. `'static` ensures the future can outlive the source
/// reference -- the source itself is shared via `Arc`, so this is no
/// stricter than the existing FFI handle ownership.
pub trait TileSource: Send + Sync + 'static {
    /// Asynchronously read the bytes for the tile at `coord`. The returned
    /// future is driven by the caller's tokio runtime; on completion the
    /// streaming machinery validates the blob and forwards it to
    /// [`crate::tiled::TiledNavMesh::load_tile_from_bytes`].
    fn load_tile_bytes(&self, coord: TileCoord) -> TileLoadFuture;
}

/// Failure modes for [`TileSource::load_tile_bytes`].
///
/// `Io` and `Decode` carry [`String`] payloads rather than concrete error
/// types so the trait surface stays free of crate-specific dependencies
/// (e.g. `std::io::Error` for filesystem sources, network errors for
/// remote sources) -- callers stringify on the way in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TileSourceError {
    /// The requested tile has no backing data in this source.
    NotFound,
    /// The underlying I/O subsystem failed.
    Io(String),
    /// The bytes were read but did not decode as a valid ATIL blob.
    Decode(String),
}

impl fmt::Display for TileSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TileSourceError::NotFound => write!(f, "tile not found"),
            TileSourceError::Io(msg) => write!(f, "tile I/O error: {msg}"),
            TileSourceError::Decode(msg) => write!(f, "tile decode error: {msg}"),
        }
    }
}

impl Error for TileSourceError {}

/// Filesystem-backed [`TileSource`]. Looks up tiles on disk under a fixed
/// directory using a configurable filename pattern. The default pattern is
/// `"tile_{x}_{z}.atil"` -- with `{x}` and `{z}` substituted for the
/// requested coordinate -- so the on-disk layout is
/// `tile_dir/tile_<x>_<z>.atil`.
///
/// Reads go through [`tokio::fs::read`] so they yield to the runtime
/// rather than blocking a worker thread.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct FilesystemTileSource {
    tile_dir: PathBuf,
    name_pattern: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl FilesystemTileSource {
    /// Construct a filesystem source rooted at `tile_dir`. Files are
    /// expected at `tile_dir/tile_{x}_{z}.atil`.
    pub fn new(tile_dir: impl Into<PathBuf>) -> Self {
        Self {
            tile_dir: tile_dir.into(),
            name_pattern: "tile_{x}_{z}.atil".to_string(),
        }
    }

    /// Construct a filesystem source with a custom filename pattern. The
    /// pattern must contain `{x}` and `{z}` placeholders for the tile
    /// coordinate (each may appear at most once); they are substituted with
    /// the integer coords for each load.
    pub fn with_pattern(tile_dir: impl Into<PathBuf>, pattern: impl Into<String>) -> Self {
        Self {
            tile_dir: tile_dir.into(),
            name_pattern: pattern.into(),
        }
    }

    /// Resolved on-disk path for tile `coord`.
    pub fn path_for(&self, coord: TileCoord) -> PathBuf {
        let filename = self
            .name_pattern
            .replace("{x}", &coord.x.to_string())
            .replace("{z}", &coord.z.to_string());
        self.tile_dir.join(filename)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl TileSource for FilesystemTileSource {
    fn load_tile_bytes(&self, coord: TileCoord) -> TileLoadFuture {
        let path = self.path_for(coord);
        Box::pin(async move {
            match tokio::fs::read(&path).await {
                Ok(bytes) => Ok(bytes),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    Err(TileSourceError::NotFound)
                }
                Err(err) => Err(TileSourceError::Io(err.to_string())),
            }
        })
    }
}

/// Retry behavior applied when a [`TileSource`] returns an error. The
/// streaming subsystem treats decode failures and source errors uniformly:
/// each failure increments the per-tile attempt counter and, while
/// `attempts <= max_retries`, schedules a delayed retry. Once the counter
/// exceeds `max_retries` the failure is final and the tile is dropped from
/// the pending set.
///
/// Backoff is exponential: each retry waits
/// `min(initial_backoff_ms * backoff_multiplier^attempts, max_backoff_ms)`
/// milliseconds. With the defaults this means a sequence of `100ms, 200ms,
/// 400ms, ...` retries -- callers wanting a different cadence can tune
/// `backoff_multiplier` (e.g. `1.0` for fixed delay).
///
/// `max_retries = 0` (the default) preserves the prior single-attempt
/// behaviour: any failure is immediate and terminal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileRetryPolicy {
    /// Maximum number of retry attempts after the initial failure. `0`
    /// means no retry (a single failure is terminal); `3` means up to
    /// four total attempts (initial + 3 retries).
    pub max_retries: u32,
    /// First-retry delay in milliseconds. Backoff for attempt `n` is
    /// `min(initial_backoff_ms * backoff_multiplier^n, max_backoff_ms)`.
    pub initial_backoff_ms: u32,
    /// Multiplier applied per attempt. Values below `1.0` are clamped to
    /// `1.0` to avoid shrinking delays. `2.0` (the default) doubles the
    /// delay each attempt.
    pub backoff_multiplier: f32,
    /// Cap on the per-retry delay in milliseconds. Backoff never exceeds
    /// this regardless of `backoff_multiplier`.
    pub max_backoff_ms: u32,
}

impl Default for TileRetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 0,
            initial_backoff_ms: 100,
            backoff_multiplier: 2.0,
            max_backoff_ms: 5000,
        }
    }
}

/// Policy describing what to load and what to drop. The owning anchor moves
/// each frame (typically the camera or focal entity); the policy is
/// re-applied on every [`crate::tiled::TiledNavMesh::tick_streaming`] call.
///
/// * `anchor` -- world-space focal point. Tiles whose AABB intersects the
///   sphere `(anchor, prefetch_radius)` are kept loaded.
/// * `prefetch_radius` -- world units. Larger values pull in more tiles;
///   when memory is the constraint, raise `max_loaded_tiles` together.
/// * `max_loaded_tiles` -- ceiling on resident tile count. When the loaded
///   set grows beyond this, the LRU eviction pass drops the least-recently-
///   accessed tiles. In-range tiles are never evicted; if the budget is
///   smaller than the in-range set we log a warning and stop early.
/// * `retry_policy` -- exponential-backoff retry behaviour for transient
///   [`TileSource`] failures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileStreamingPolicy {
    /// World-space focal point.
    pub anchor: Vec3,
    /// Prefetch sphere radius around `anchor`.
    pub prefetch_radius: f32,
    /// Cap on the number of loaded tiles. The LRU eviction pass enforces it.
    pub max_loaded_tiles: usize,
    /// Retry behaviour applied to [`TileSource`] failures.
    pub retry_policy: TileRetryPolicy,
}

impl Default for TileStreamingPolicy {
    fn default() -> Self {
        Self {
            anchor: Vec3::ZERO,
            prefetch_radius: 0.0,
            max_loaded_tiles: usize::MAX,
            retry_policy: TileRetryPolicy::default(),
        }
    }
}

/// Counters returned by [`crate::tiled::TiledNavMesh::tick_streaming`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StreamingTickResult {
    /// Tiles successfully loaded this tick (drained from pending into the
    /// tile set).
    pub loaded: u32,
    /// Tiles unloaded this tick (LRU eviction or explicit out-of-range
    /// removal).
    pub unloaded: u32,
    /// Tiles still in flight at the end of this tick (the
    /// `TileSource::load_tile_bytes` future has been spawned but not
    /// completed).
    pub pending: u32,
    /// Tiles whose load failed this tick (the source returned an error).
    /// Failures are logged via `tracing::warn`.
    pub failed: u32,
    /// Programmatic budget-conflict signal: how many in-range tiles
    /// exceed `max_loaded_tiles` for this policy. When non-zero the
    /// eviction pass cannot get the loaded set under budget without
    /// dropping in-range tiles -- the prior tracing::warn is still
    /// emitted, but callers needing to react (e.g. raise the budget or
    /// shrink the prefetch radius) can observe the value directly.
    pub excess_in_range: u32,
}

/// XZ-only sphere/rectangle overlap test used by the streaming pass to
/// classify in-range tiles. The Y axis is ignored because tile footprints
/// are flat in XZ.
pub(crate) fn sphere_overlaps_tile_xz(
    sphere_center_xz: (f32, f32),
    radius: f32,
    tile_min: Vec3,
    tile_max: Vec3,
) -> bool {
    if !(radius.is_finite() && radius >= 0.0) {
        return false;
    }
    let cx = sphere_center_xz.0.clamp(tile_min.x, tile_max.x);
    let cz = sphere_center_xz.1.clamp(tile_min.z, tile_max.z);
    let dx = cx - sphere_center_xz.0;
    let dz = cz - sphere_center_xz.1;
    dx * dx + dz * dz <= radius * radius
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sphere_overlap_handles_inside_outside() {
        let tile_min = Vec3::new(0.0, 0.0, 0.0);
        let tile_max = Vec3::new(10.0, 0.0, 10.0);
        assert!(sphere_overlaps_tile_xz((5.0, 5.0), 1.0, tile_min, tile_max));
        assert!(sphere_overlaps_tile_xz(
            (-1.0, 5.0),
            2.0,
            tile_min,
            tile_max
        ));
        assert!(!sphere_overlaps_tile_xz(
            (50.0, 50.0),
            1.0,
            tile_min,
            tile_max
        ));
    }

    #[test]
    fn filesystem_source_resolves_path() {
        let src = FilesystemTileSource::new("/tmp/tiles");
        let p = src.path_for(TileCoord::new(2, -3));
        assert_eq!(p.to_string_lossy(), "/tmp/tiles/tile_2_-3.atil");
    }

    #[test]
    fn filesystem_source_with_pattern() {
        let src = FilesystemTileSource::with_pattern("/tmp", "t-{x}-{z}.bin");
        let p = src.path_for(TileCoord::new(1, 1));
        assert_eq!(p.to_string_lossy(), "/tmp/t-1-1.bin");
    }
}
