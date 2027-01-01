use acacia_core::engine::ToGlam;
use acacia_core::{Aabb3D, Vector3};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use acacia_navigation::agent_type::NavAgentTypeId;
use glam::Vec3;
use hashbrown::{HashMap, HashSet};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::tiled_streaming::{
    StreamingTickResult, TileRetryPolicy, TileSource, TileSourceError, TileStreamingPolicy, sphere_overlaps_tile_xz,
};

use crate::nav_mesh::NavMeshPolygon3D;

use super::TileCoord;
use super::format::{NavMeshTile, PORTAL_EDGE_EPS, TileDeserializeError, TilePortal, read_tile};
use super::tile_bvh::TileBvh;

/// A collection of [`NavMeshTile`] entries addressed by [`TileCoord`], plus a
/// global tile-level BVH for AABB-to-tile lookup.
///
/// Tiles can be loaded and unloaded at runtime; loaded tiles participate in
/// queries, unloaded coords are treated as obstacles (paths cannot cross
/// into them). The global tile BVH is rebuilt on every load/unload --
/// O(N) where N is the loaded tile count; tolerable in the sub-1000-tile
/// regime targeted by v1.
///
/// ## Interior mutability and the generation counter
///
/// Mutating the tile set is done via `&self` (`load_tile`, `unload_tile`) and
/// uses an interior [`RwLock`] so a single `Arc<TiledNavMesh>` can be shared
/// between holders (the FFI handle registry, [`crate::NavigationWorld3D`],
/// outstanding [`TiledNavMeshQuery`] instances) and observe each other's
/// mutations.
///
/// A monotonic [`AtomicU64`] [`generation`](Self::generation) counter is
/// bumped (via `fetch_add(1, AcqRel)`) on every successful mutation.
/// Cached paths held by agents compare their last-seen generation against the
/// current one (loaded with `Acquire`) and re-plan on mismatch, so a tile
/// load/unload during traversal invalidates any path that depended on the
/// pre-mutation tile set. The counter starts at `1`; `0` is reserved as the
/// "never queried" sentinel agents use as their initial state.
#[derive(Debug, Default)]
pub struct TiledNavMesh {
    tile_size: f32,
    agent_type_id: NavAgentTypeId,
    /// Monotonic mutation counter. See struct-level docs.
    generation: AtomicU64,
    inner: RwLock<TiledNavMeshInner>,
    /// Streaming subsystem state. Held in its own `Mutex` so the
    /// [`tick_streaming`](Self::tick_streaming) write path does not contend
    /// with read-side queries holding `inner` for read.
    streaming: Mutex<StreamingState>,
}

/// Interior-mutable storage for [`TiledNavMesh`]. Guards the per-tile map and
/// the global tile BVH so mutations through `&TiledNavMesh` can take a write
/// lock while concurrent queries take a read lock.
#[derive(Debug, Default)]
pub(super) struct TiledNavMeshInner {
    pub(super) tiles: BTreeMap<TileCoord, Arc<NavMeshTile>>,
    /// Global tile BVH. Built over the loaded tiles' world AABBs. The leaf
    /// payload is the tile coord encoded as the index in `tile_index_order`.
    pub(super) tile_bvh: TileBvh,
    /// For each loaded tile, the polygon each of its portals leads to in the
    /// tile across it, in the order of the tile's portals: `None` while that
    /// tile is not loaded or has no edge matching the portal. Brought up to
    /// date on every load and unload, so a path search reads a link and
    /// never scans a neighbor's polygons.
    portal_targets: BTreeMap<TileCoord, PortalTargets>,
}

/// The polygon each portal of one tile leads to. See
/// [`TiledNavMeshInner::portal_targets`].
pub(super) type PortalTargets = Arc<Vec<Option<u32>>>;

impl TiledNavMeshInner {
    /// Bring the portal targets up to date after the tile at `changed` was
    /// loaded, replaced or unloaded: the targets of that tile's own portals
    /// and of every portal of another tile that leads into it.
    fn relink_portals(&mut self, changed: TileCoord) {
        let Self {
            tiles, portal_targets, ..
        } = self;
        let target = |portal: &TilePortal| {
            tiles
                .get(&portal.to_tile)
                .and_then(|neighbor| portal_destination(neighbor, portal))
        };
        match tiles.get(&changed) {
            Some(tile) => {
                portal_targets.insert(changed, Arc::new(tile.portals.iter().map(target).collect()));
            }
            None => {
                portal_targets.remove(&changed);
            }
        }
        for (coord, tile) in tiles.iter() {
            if *coord == changed || tile.portals.iter().all(|portal| portal.to_tile != changed) {
                continue;
            }
            let Some(targets) = portal_targets.get_mut(coord) else {
                continue;
            };
            for (slot, portal) in Arc::make_mut(targets).iter_mut().zip(&tile.portals) {
                if portal.to_tile == changed {
                    *slot = target(portal);
                }
            }
        }
    }
}

/// The polygon of `neighbor` that `portal` leads to: the first one with an
/// edge whose endpoints match the portal's within [`PORTAL_EDGE_EPS`].
/// `None` when no edge matches, which is a partition consistency error.
fn portal_destination(neighbor: &NavMeshTile, portal: &TilePortal) -> Option<u32> {
    let polygons = neighbor.mesh.polygons();
    let vertices = neighbor.mesh.vertices();
    let ea = portal.edge_a;
    let eb = portal.edge_b;
    for (idx, poly) in polygons.iter().enumerate() {
        let take = poly.vertex_count.min(6) as usize;
        for slot in 0..take {
            let v0 = poly.vertex_indices[slot];
            let v1 = poly.vertex_indices[(slot + 1) % take];
            if v0 == NavMeshPolygon3D::SENTINEL || v1 == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            let p0 = match vertices.get(v0 as usize) {
                Some(v) => *v,
                None => continue,
            };
            let p1 = match vertices.get(v1 as usize) {
                Some(v) => *v,
                None => continue,
            };
            // Edges are stored CCW on each side, so the matching edge on the
            // neighbor is (p1, p0) reversed. Accept either orientation to
            // tolerate minor inconsistencies.
            if (vec3_close(p0, eb) && vec3_close(p1, ea)) || (vec3_close(p0, ea) && vec3_close(p1, eb)) {
                return Some(idx as u32);
            }
        }
    }
    None
}

fn vec3_close(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() <= PORTAL_EDGE_EPS && (a.y - b.y).abs() <= PORTAL_EDGE_EPS && (a.z - b.z).abs() <= PORTAL_EDGE_EPS
}

type TileLoadResult = Result<Vec<u8>, TileSourceError>;
type CompletedTileLoad = (TileCoord, TileLoadResult);

/// State backing the streaming subsystem. See
/// [`crate::tiled_streaming`] for the public types and
/// [`TiledNavMesh::tick_streaming`] for the driving routine.
#[derive(Default)]
struct StreamingState {
    /// LRU bookkeeping. Keyed by tile coord; the value is a monotonic
    /// `u64` tick number from [`Self::next_lru_tick`]. A larger value
    /// means more recently accessed. Using a counter rather than
    /// `Instant` keeps ordering independent of clock behavior and free
    /// of platform-specific monotonicity quirks.
    last_access: HashMap<TileCoord, u64>,
    /// Monotonic counter incremented on every LRU bump. Pre-incremented
    /// before assignment so the first observed value is `1`. Overflows
    /// after roughly 600 years at one bump per nanosecond -- not a real
    /// concern for any plausible game-process lifetime, so no
    /// wrap-around bookkeeping is required.
    next_lru_tick: u64,
    /// Tiles whose async load has been spawned but not yet drained,
    /// plus the retry bookkeeping for each.
    pending: HashMap<TileCoord, PendingLoad>,
    /// Receiver side of the completion channel. The sender half is cloned
    /// into each spawned load future; the receiver is drained on every
    /// [`tick_streaming`](TiledNavMesh::tick_streaming) call via
    /// `try_recv` so the tick is non-blocking.
    completed_rx: Option<UnboundedReceiver<CompletedTileLoad>>,
    /// Sender half kept alive alongside the receiver so an empty channel
    /// does not synthesize spurious `Closed` errors when no loads are in
    /// flight.
    completed_tx: Option<UnboundedSender<CompletedTileLoad>>,
    /// Bytes source. `None` until [`TiledNavMesh::set_streaming_source`] is
    /// called.
    source: Option<Arc<dyn TileSource>>,
    /// Active streaming policy. `None` until
    /// [`TiledNavMesh::set_streaming_policy`] is called.
    policy: Option<TileStreamingPolicy>,
}

/// Per-tile bookkeeping for an in-flight (or scheduled-retry) load.
/// Stored in [`StreamingState::pending`] keyed by [`TileCoord`].
#[derive(Debug, Clone, Copy)]
struct PendingLoad {
    /// Number of load attempts that have completed so far. Initially `0`
    /// when the first attempt is spawned; incremented when an attempt
    /// finishes with `Err(_)` and gets re-scheduled. When this hits the
    /// retry policy's `max_retries`, the next failure is final.
    attempts: u32,
    /// Earliest wall-clock time at which the next attempt may run.
    /// On the initial spawn this is `Instant::now()` (no delay); when
    /// a retry is scheduled after a failure it is `now + backoff`.
    /// `Instant` is fine here -- we compare against `now()` rather than
    /// using it as a sort key, so monotonicity is enough.
    next_attempt_at: Instant,
    /// Whether a future is currently in flight for this attempt. False
    /// while a tile is sitting in the pending map waiting for its
    /// `next_attempt_at` to elapse.
    in_flight: bool,
}

impl std::fmt::Debug for StreamingState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Skip the `Arc<dyn TileSource>` field because the trait does not
        // require `Debug`; report only the surface-level state needed for
        // tests and diagnostics.
        f.debug_struct("StreamingState")
            .field("last_access_count", &self.last_access.len())
            .field("pending_count", &self.pending.len())
            .field("has_source", &self.source.is_some())
            .field("policy", &self.policy)
            .finish()
    }
}

impl TiledNavMesh {
    /// Construct an empty tiled navmesh with the given uniform tile size.
    pub fn new(tile_size: f32, agent_type_id: NavAgentTypeId) -> Self {
        Self {
            tile_size: tile_size.max(f32::MIN_POSITIVE),
            agent_type_id,
            generation: AtomicU64::new(1),
            inner: RwLock::new(TiledNavMeshInner::default()),
            streaming: Mutex::new(StreamingState::default()),
        }
    }

    /// Uniform tile size in world units.
    pub fn tile_size(&self) -> f32 {
        self.tile_size
    }

    /// Agent type identifier shared by all tiles in this container.
    pub fn agent_type_id(&self) -> NavAgentTypeId {
        self.agent_type_id
    }

    /// Current generation counter. Bumped on every successful
    /// [`load_tile`](Self::load_tile) or [`unload_tile`](Self::unload_tile)
    /// call. Cached-path holders compare their last-seen value against this
    /// to detect tile-set changes; the read uses `Acquire` so any mutation
    /// that bumped the counter is fully visible.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Snapshot of currently-loaded tile coordinates in deterministic order
    /// (BTreeMap ordering). Returns an owned `Vec` because the lock cannot be
    /// held across the iteration.
    pub fn loaded_tiles(&self) -> Vec<TileCoord> {
        let inner = self.inner_read();
        inner.tiles.keys().copied().collect()
    }

    /// Number of currently loaded tiles.
    pub fn loaded_tile_count(&self) -> usize {
        let inner = self.inner_read();
        inner.tiles.len()
    }

    /// Whether the given coordinate is currently loaded.
    pub fn is_loaded(&self, coord: TileCoord) -> bool {
        let inner = self.inner_read();
        inner.tiles.contains_key(&coord)
    }

    /// Fetch a loaded tile by coordinate. Returns an `Arc<NavMeshTile>` so
    /// callers can drop the lock before using the tile contents. The clone
    /// is cheap (refcount bump on the per-tile `Arc`).
    pub fn tile(&self, coord: TileCoord) -> Option<Arc<NavMeshTile>> {
        let inner = self.inner_read();
        inner.tiles.get(&coord).cloned()
    }

    /// A loaded tile with the polygon each of its portals leads to, both
    /// read under one lock.
    pub(super) fn tile_with_portal_targets(&self, coord: TileCoord) -> Option<(Arc<NavMeshTile>, PortalTargets)> {
        let inner = self.inner_read();
        Some((
            inner.tiles.get(&coord)?.clone(),
            inner.portal_targets.get(&coord)?.clone(),
        ))
    }

    /// Load (or replace) the tile at the given coordinate. The supplied
    /// tile's coord is overwritten with `coord` so callers can stream
    /// fragments that originated from a different bake without juggling
    /// metadata. Rebuilds the global tile BVH, links the portals into and
    /// out of the tile, and bumps [`generation`](Self::generation).
    pub fn load_tile(&self, coord: TileCoord, mut tile: NavMeshTile) {
        tile.coord = coord;
        {
            let mut inner = self.inner_write();
            inner.tiles.insert(coord, Arc::new(tile));
            inner.rebuild_tile_bvh();
            inner.relink_portals(coord);
        }
        self.touch_streaming_lru(coord);
        self.bump_generation();
    }

    /// Internal helper: parse an ATIL blob and load the resulting tile.
    pub(crate) fn load_tile_from_bytes(&self, bytes: &[u8]) -> Result<TileCoord, TileDeserializeError> {
        let tile = read_tile(bytes)?;
        let coord = tile.coord;
        self.load_tile(coord, tile);
        Ok(coord)
    }

    /// Unload the tile at the given coordinate (no-op if not loaded).
    /// Rebuilds the global tile BVH and bumps
    /// [`generation`](Self::generation) when a tile was actually removed.
    pub fn unload_tile(&self, coord: TileCoord) -> bool {
        let removed = {
            let mut inner = self.inner_write();
            let removed = inner.tiles.remove(&coord).is_some();
            if removed {
                inner.rebuild_tile_bvh();
                inner.relink_portals(coord);
            }
            removed
        };
        if removed {
            self.forget_streaming_lru(coord);
            self.bump_generation();
        }
        removed
    }

    /// Lookup of all currently-loaded tiles whose world AABB overlaps the
    /// query AABB. The result is in deterministic (BTreeMap) order.
    pub fn query_tiles_in_aabb(&self, min: Vector3, max: Vector3) -> Vec<TileCoord> {
        let inner = self.inner_read();
        inner
            .tile_bvh
            .query_aabb(min.to_glam(), max.to_glam())
            .into_iter()
            .filter_map(|leaf| inner.tile_bvh.coord_of(leaf))
            .collect()
    }

    /// World-space bounds of all loaded tiles, or `None` if empty.
    pub fn bounds(&self) -> Option<Aabb3D> {
        let inner = self.inner_read();
        if inner.tiles.is_empty() {
            return None;
        }
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for tile in inner.tiles.values() {
            min = min.min(tile.tile_aabb.0);
            max = max.max(tile.tile_aabb.1);
        }
        Some(acacia_core::engine::aabb3d(min, max))
    }

    /// Set the [`TileSource`] consulted by [`tick_streaming`](Self::tick_streaming)
    /// to fetch tiles inside the prefetch radius. Replaces any previously
    /// installed source.
    pub(crate) fn set_streaming_source(&self, source: Arc<dyn TileSource>) {
        let mut state = self.streaming_lock();
        state.source = Some(source);
        Self::ensure_streaming_channel(&mut state);
    }

    /// Set the [`TileStreamingPolicy`] driving [`tick_streaming`](Self::tick_streaming).
    /// Replaces any previously installed policy.
    pub(crate) fn set_streaming_policy(&self, policy: TileStreamingPolicy) {
        let mut state = self.streaming_lock();
        state.policy = Some(policy);
        Self::ensure_streaming_channel(&mut state);
    }

    /// Whether the streaming subsystem has both a source and a policy
    /// installed. Useful as a probe before driving the policy.
    pub fn has_streaming_config(&self) -> bool {
        let state = self.streaming_lock();
        state.source.is_some() && state.policy.is_some()
    }

    /// Drive the streaming policy one tick.
    ///
    /// Workflow:
    /// 1. Compute the target set: every [`TileCoord`] whose XZ AABB
    ///    intersects the sphere `(policy.anchor, policy.prefetch_radius)`.
    /// 2. For each target that is not already loaded and not in flight,
    ///    spawn `source.load_tile_bytes(coord)` on `runtime` and record
    ///    the coord in the pending map. Pending entries whose retry
    ///    `next_attempt_at` lies in the future are skipped until their
    ///    backoff has elapsed. The result is forwarded through an
    ///    unbounded mpsc channel back into the streaming state.
    /// 3. Drain the channel via `try_recv`: successes go through
    ///    [`load_tile_from_bytes`](Self::load_tile_from_bytes) (bumping
    ///    the generation counter and rebuilding the tile BVH). Failures
    ///    consult the policy's `retry_policy`: if `attempts < max_retries`
    ///    the entry stays pending with a fresh `next_attempt_at`; once
    ///    retries are exhausted the failure is final and `failed` is
    ///    incremented. All failures are also logged via `tracing::warn`.
    /// 4. LRU eviction pass: if the loaded count exceeds
    ///    `policy.max_loaded_tiles`, sort loaded tiles by their last
    ///    access tick and unload the oldest ones until the budget is
    ///    met. In-range tiles (those inside the prefetch sphere) are
    ///    never evicted; if the budget is smaller than the in-range set,
    ///    a `tracing::warn!` is emitted and the pass stops early. The
    ///    overshoot is also reported in
    ///    [`StreamingTickResult::excess_in_range`] for programmatic
    ///    consumers.
    ///
    /// Returns a [`StreamingTickResult`] with the counters this tick
    /// produced.
    pub(crate) fn tick_streaming(&self, runtime: &tokio::runtime::Handle) -> StreamingTickResult {
        let mut result = StreamingTickResult::default();

        // Snapshot the policy and source without holding the streaming lock
        // across the future spawn; we re-take the lock for state mutations.
        let (source, policy) = {
            let mut state = self.streaming_lock();
            Self::ensure_streaming_channel(&mut state);
            let source = match state.source.as_ref() {
                Some(s) => s.clone(),
                None => return result,
            };
            let policy = match state.policy {
                Some(p) => p,
                None => return result,
            };
            (source, policy)
        };
        let now = Instant::now();
        let retry_policy = policy.retry_policy;

        // Step 1: compute target set.
        let target_set = self.compute_target_set(policy);

        // Step 2: spawn loads. For each in-range tile that is not loaded and
        // is not already in flight, create or update a pending entry. If the
        // entry exists from a prior failed attempt, only re-spawn once its
        // `next_attempt_at` has elapsed.
        for &coord in &target_set {
            if self.is_loaded(coord) {
                continue;
            }
            let tx_clone = {
                let mut state = self.streaming_lock();
                let entry = state.pending.get(&coord).copied();
                match entry {
                    Some(p) if p.in_flight => {
                        // Already loading -- nothing to do.
                        continue;
                    }
                    Some(p) if p.next_attempt_at > now => {
                        // Retry scheduled in the future; defer.
                        continue;
                    }
                    _ => {}
                }
                // Insert or update the entry as in-flight. Preserve the
                // attempts counter when re-spawning a retry.
                let attempts = entry.map(|p| p.attempts).unwrap_or(0);
                state.pending.insert(
                    coord,
                    PendingLoad {
                        attempts,
                        next_attempt_at: now,
                        in_flight: true,
                    },
                );
                match state.completed_tx.as_ref().cloned() {
                    Some(tx) => tx,
                    None => {
                        // Channel construction lives behind ensure_streaming_channel,
                        // which we called above. Defensive guard only.
                        state.pending.remove(&coord);
                        continue;
                    }
                }
            };
            let source_clone = source.clone();
            runtime.spawn(async move {
                let res = source_clone.load_tile_bytes(coord).await;
                // If the receiver was dropped the navmesh is being torn down;
                // ignore the send error rather than panic.
                let _ = tx_clone.send((coord, res));
            });
        }

        // Step 3: drain ready completions (non-blocking).
        loop {
            let next = {
                let mut state = self.streaming_lock();
                let rx = match state.completed_rx.as_mut() {
                    Some(rx) => rx,
                    None => break,
                };
                match rx.try_recv() {
                    Ok(msg) => Some(msg),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => None,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => None,
                }
            };
            match next {
                None => break,
                Some((coord, Ok(bytes))) => match self.load_tile_from_bytes(&bytes) {
                    Ok(loaded_coord) => {
                        self.touch_streaming_lru(loaded_coord);
                        result.loaded = result.loaded.saturating_add(1);
                        let mut state = self.streaming_lock();
                        state.pending.remove(&coord);
                    }
                    Err(err) => {
                        tracing::warn!(?coord, ?err, "tile streaming: failed to decode tile blob");
                        self.handle_load_failure(&retry_policy, coord, now, &mut result);
                    }
                },
                Some((coord, Err(err))) => {
                    tracing::warn!(?coord, %err, "tile streaming: source returned an error");
                    self.handle_load_failure(&retry_policy, coord, now, &mut result);
                }
            }
        }

        // Step 4: LRU eviction pass. `excess_in_range` reports how many
        // in-range tiles exceed `max_loaded_tiles`; callers can use it as
        // a programmatic counterpart to the previous tracing::warn signal.
        let in_range_count = target_set.len() as u32;
        let budget = policy.max_loaded_tiles as u32;
        let excess_in_range = in_range_count.saturating_sub(budget);
        result.excess_in_range = excess_in_range;
        if policy.max_loaded_tiles < usize::MAX {
            let loaded = self.loaded_tiles();
            if loaded.len() > policy.max_loaded_tiles {
                let in_range: HashSet<TileCoord> = target_set.iter().copied().collect();
                let mut candidates: Vec<(TileCoord, u64)> = {
                    let state = self.streaming_lock();
                    loaded
                        .iter()
                        .filter(|c| !in_range.contains(*c))
                        .map(|c| {
                            (
                                *c,
                                // Tiles missing a last_access entry are treated
                                // as the oldest (tick 0) so they are evicted first.
                                state.last_access.get(c).copied().unwrap_or(0),
                            )
                        })
                        .collect()
                };
                candidates.sort_by_key(|(_, t)| *t);
                let mut current_count = loaded.len();
                if in_range.len() > policy.max_loaded_tiles {
                    tracing::warn!(
                        in_range = in_range.len(),
                        budget = policy.max_loaded_tiles,
                        "tile streaming: in-range tiles exceed max_loaded_tiles budget; some \
                         tiles will remain over budget"
                    );
                }
                for (coord, _) in candidates {
                    if current_count <= policy.max_loaded_tiles {
                        break;
                    }
                    if self.unload_tile(coord) {
                        result.unloaded = result.unloaded.saturating_add(1);
                        current_count = current_count.saturating_sub(1);
                    }
                }
            }
        }

        // Final pending count.
        let state = self.streaming_lock();
        result.pending = state.pending.len() as u32;
        result
    }

    /// React to a tile load failure: either schedule a retry (incrementing
    /// the attempts counter) or give up and bump the failure counter.
    /// Backoff is `min(initial * multiplier^attempts, max)` clamped to the
    /// policy's cap.
    fn handle_load_failure(
        &self,
        retry: &TileRetryPolicy,
        coord: TileCoord,
        now: Instant,
        result: &mut StreamingTickResult,
    ) {
        let mut state = self.streaming_lock();
        let prev = state.pending.get(&coord).copied();
        let attempts_so_far = prev.map(|p| p.attempts).unwrap_or(0);
        let next_attempts = attempts_so_far.saturating_add(1);
        if next_attempts > retry.max_retries {
            // Final failure -- drop from pending and report.
            state.pending.remove(&coord);
            result.failed = result.failed.saturating_add(1);
            return;
        }
        // Schedule a retry. Backoff doubles (or scales by multiplier) with
        // each prior attempt, capped at `max_backoff_ms`. We compute the
        // delay using f32 math to avoid integer overflow on long chains.
        let multiplier = retry.backoff_multiplier.max(1.0);
        let base = retry.initial_backoff_ms as f32;
        let raw = base * multiplier.powi(attempts_so_far as i32);
        let cap = retry.max_backoff_ms as f32;
        let delay_ms = raw.min(cap).max(0.0) as u64;
        let next_attempt_at = now
            .checked_add(std::time::Duration::from_millis(delay_ms))
            .unwrap_or(now);
        state.pending.insert(
            coord,
            PendingLoad {
                attempts: next_attempts,
                next_attempt_at,
                in_flight: false,
            },
        );
    }

    /// Snapshot of the currently-pending tile coordinates. Mainly used by
    /// tests to assert the streaming machinery is making forward progress.
    pub fn pending_streaming_tiles(&self) -> Vec<TileCoord> {
        let state = self.streaming_lock();
        let mut v: Vec<TileCoord> = state.pending.keys().copied().collect();
        v.sort();
        v
    }

    fn compute_target_set(&self, policy: TileStreamingPolicy) -> Vec<TileCoord> {
        let radius = policy.prefetch_radius;
        if !(radius.is_finite() && radius >= 0.0) {
            return Vec::new();
        }
        let anchor_xz = (policy.anchor.x, policy.anchor.z);
        let size = self.tile_size;
        // Determine the integer tile band of the bounding rectangle of the
        // sphere in XZ. floor() on the min, ceil() on the max so the band
        // overshoots rather than undershoots on the edge case.
        let x_min = ((anchor_xz.0 - radius) / size).floor() as i32;
        let x_max = ((anchor_xz.0 + radius) / size).ceil() as i32;
        let z_min = ((anchor_xz.1 - radius) / size).floor() as i32;
        let z_max = ((anchor_xz.1 + radius) / size).ceil() as i32;
        let mut out: Vec<TileCoord> = Vec::new();
        for x in x_min..x_max {
            for z in z_min..z_max {
                let coord = TileCoord::new(x, z);
                let tile_min = Vec3::new(x as f32 * size, 0.0, z as f32 * size);
                let tile_max = Vec3::new((x as f32 + 1.0) * size, 0.0, (z as f32 + 1.0) * size);
                if sphere_overlaps_tile_xz(anchor_xz, radius, tile_min, tile_max) {
                    out.push(coord);
                }
            }
        }
        out
    }

    fn touch_streaming_lru(&self, coord: TileCoord) {
        let mut state = self.streaming_lock();
        Self::bump_lru(&mut state, coord);
    }

    /// Batched LRU bump for an iterator of coords. Acquires the streaming
    /// lock once for the whole batch -- callers should prefer this over
    /// repeated [`touch_streaming_lru`](Self::touch_streaming_lru) calls
    /// when bumping a corridor's worth of tiles.
    pub(super) fn touch_streaming_lru_batch<I: IntoIterator<Item = TileCoord>>(&self, coords: I) {
        let mut state = self.streaming_lock();
        for coord in coords {
            Self::bump_lru(&mut state, coord);
        }
    }

    fn bump_lru(state: &mut StreamingState, coord: TileCoord) {
        state.next_lru_tick = state.next_lru_tick.wrapping_add(1);
        state.last_access.insert(coord, state.next_lru_tick);
    }

    fn forget_streaming_lru(&self, coord: TileCoord) {
        let mut state = self.streaming_lock();
        state.last_access.remove(&coord);
    }

    fn ensure_streaming_channel(state: &mut StreamingState) {
        if state.completed_rx.is_none() || state.completed_tx.is_none() {
            let (tx, rx) = unbounded_channel();
            state.completed_tx = Some(tx);
            state.completed_rx = Some(rx);
        }
    }

    fn streaming_lock(&self) -> std::sync::MutexGuard<'_, StreamingState> {
        match self.streaming.lock() {
            Ok(g) => g,
            Err(poison) => poison.into_inner(),
        }
    }

    fn inner_read(&self) -> std::sync::RwLockReadGuard<'_, TiledNavMeshInner> {
        match self.inner.read() {
            Ok(g) => g,
            Err(poison) => poison.into_inner(),
        }
    }

    fn inner_write(&self) -> std::sync::RwLockWriteGuard<'_, TiledNavMeshInner> {
        match self.inner.write() {
            Ok(g) => g,
            Err(poison) => poison.into_inner(),
        }
    }

    fn bump_generation(&self) {
        // AcqRel: the canonical ordering for read-modify-write counters that
        // both publish prior mutations (Release) and need to observe their
        // own load (Acquire) within the fetch_add. Readers use Acquire on
        // `generation()` so they always see fully-published mutations.
        self.generation.fetch_add(1, Ordering::AcqRel);
    }
}
