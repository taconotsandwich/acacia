//! Offline navmesh baking pipeline. Follows the Recast algorithm (Mononen
//! 2009) reimplemented in safe Rust:
//!
//! 1. [`voxelize`] - rasterize input triangles into a solid-span heightfield
//!    and collapse to a [`voxelize::CompactHeightfield`] under slope /
//!    clearance / step-height filters.
//! 2. [`region`] - distance field + watershed (or monotone) partition into
//!    contiguous walkable regions.
//! 3. [`contour`] - trace + Douglas-Peucker simplify each region's boundary.
//! 4. [`mesh`] - ear-clip triangulate, merge into convex polygons, build
//!    adjacency.
//! 5. [`detail`] - per-polygon detail mesh via heightfield sampling.
//!
//! Build-time obstacle carving is folded into stage 1 (spans inside the
//! obstacle's expanded footprint are marked non-walkable before the region
//! pass runs). Off-mesh links pass through unchanged.

pub(crate) mod carve;
pub(crate) mod clip;
pub(crate) mod contour;
pub(crate) mod detail;
pub mod incremental;
pub(crate) mod mesh;
pub mod progress;
pub(crate) mod region;
pub(crate) mod voxelize;

mod area_modifiers;

pub(crate) use area_modifiers::apply_area_modifiers;
pub use incremental::{rebake_region, Aabb};
pub use progress::{BakeProgress, BakeProgressCallback, BakeStage};

use glam::{Quat, Vec3};
use thiserror::Error;

use crate::agent_type::AgentType;
use crate::bvh::NavBvh;
use crate::components::AreaModifierShape;
use crate::navmesh::NavMesh;
use crate::obstacle::ObstacleShape3D;
use crate::off_mesh_link::OffMeshLink;

/// Input surface geometry for baking. Triangles defined by `vertices` /
/// `indices`. Optional area override applies a non-default area type to the
/// resulting polygons.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakeSurface {
    /// Triangle vertices.
    pub vertices: Vec<Vec3>,
    /// Triangle indices (3 per triangle).
    pub indices: Vec<u32>,
    /// Override area type. `None` = default Walkable.
    pub area_override: Option<u8>,
}

/// Input obstacle volume for baking. Carves the heightfield before region
/// building.
#[derive(Clone, Debug, PartialEq)]
pub struct BakeObstacle {
    /// Obstacle shape.
    pub shape: ObstacleShape3D,
    /// World-space transform (position, rotation).
    pub transform: (Vec3, Quat),
}

/// Bake-time area override applied to walkable surface cells whose world
/// position falls inside the volume. Authored via the
/// [`crate::components::NavMeshAreaModifier`] component or pushed manually
/// into a [`NavMeshBuilder`].
#[derive(Clone, Debug, PartialEq)]
pub struct BakeAreaModifier {
    /// Area index to apply.
    pub area: u8,
    /// Modifier volume shape.
    pub shape: AreaModifierShape,
    /// World-space position of the volume.
    pub transform_pos: Vec3,
    /// World-space rotation of the volume.
    pub transform_rot: Quat,
}

/// Bake-time parameters controlling voxelization granularity, region size,
/// and detail mesh accuracy. Defaults follow the Recast reference values.
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshBakeSettings {
    /// Voxel cell size (horizontal). Smaller = more accurate, slower bake.
    pub cell_size: f32,
    /// Voxel cell height (vertical).
    pub cell_height: f32,
    /// Minimum region area in voxel cells. Regions smaller than this are removed.
    pub min_region_area: u32,
    /// Regions smaller than this are merged into larger neighbors.
    pub merge_region_area: u32,
    /// Maximum edge length in the polygon mesh (world units).
    pub max_edge_length: f32,
    /// Maximum distance the simplified contour may deviate from the raw contour.
    pub max_simplification_error: f32,
    /// Maximum number of vertices per polygon (3-6).
    pub max_verts_per_poly: u8,
    /// Detail mesh sampling distance.
    pub detail_sample_distance: f32,
    /// Maximum error allowed in the detail mesh height.
    pub detail_sample_max_error: f32,
    /// Bake bounds (axis-aligned). `None` = auto-compute from input geometry.
    pub bounds: Option<(Vec3, Vec3)>,
    /// When `true`, both upward- and downward-facing triangles are eligible to
    /// become walkable (the slope test uses `normal.y.abs()`). This matches the
    /// original Recast behavior and is useful for input geometry whose winding
    /// is inconsistent.
    ///
    /// Defaults to `false` so that only upward-facing surfaces are walkable,
    /// matching the spec section 4 phrasing "slopes steeper than `max_slope`
    /// are non-walkable" and preventing ceilings / backward-facing quads from
    /// generating spurious walkable polygons.
    pub two_sided_surfaces: bool,
}

impl Default for NavMeshBakeSettings {
    fn default() -> Self {
        Self {
            cell_size: 0.3,
            cell_height: 0.2,
            min_region_area: 8,
            merge_region_area: 20,
            max_edge_length: 12.0,
            max_simplification_error: 1.3,
            max_verts_per_poly: 6,
            detail_sample_distance: 6.0,
            detail_sample_max_error: 1.0,
            bounds: None,
            two_sided_surfaces: false,
        }
    }
}

/// Errors produced by the baking pipeline.
#[derive(Debug, Error)]
pub enum BakeError {
    /// No input geometry was provided.
    #[error("no input geometry to bake")]
    NoGeometry,
    /// Input contained degenerate triangles or vertices.
    #[error("degenerate input geometry: {0}")]
    DegenerateInput(String),
    /// Caller-supplied bake settings were rejected (e.g. non-positive
    /// `tile_size` for [`NavMeshBuilder::bake_tiled`]).
    #[error("invalid bake settings: {reason}")]
    InvalidSettings {
        /// Human-readable explanation of which setting was rejected.
        reason: String,
    },
    /// Generic catch-all for internal failures.
    #[error("internal bake error: {0}")]
    InternalError(String),
}

/// Output of a tile-aware bake: per-tile ATIL blobs keyed by [`TileCoord`].
///
/// The wrap-and-split bake pipeline first bakes the full mesh via the
/// existing pipeline, then partitions the result into tile-sized fragments
/// (via [`NavMeshTile::from_navmesh`]) and serializes each fragment to ATIL
/// bytes that any [`crate::tiled::TiledNavMesh::load_tile_from_bytes`] caller
/// can consume directly. Empty tiles (no polygons after partition) are
/// elided so callers don't have to filter them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TiledBakeOutput {
    /// Per-tile ATIL bytes, addressable by [`TileCoord`]. Each blob is a
    /// standalone tile envelope that can be loaded into a
    /// [`crate::tiled::TiledNavMesh`] of the same `tile_size`.
    pub tiles: std::collections::HashMap<crate::tiled::TileCoord, Vec<u8>>,
    /// Uniform tile size (world units) used to partition the mesh.
    pub tile_size: f32,
}

/// Handle returned by [`NavMeshBuilder::bake_async`]. Polled for completion.
///
/// Internally a `flume::bounded(1)` receiver populated by the worker thread.
/// A cached "ready" slot is used when the caller has already taken the
/// result.
pub struct BakeHandle {
    state: BakeHandleState,
}

enum BakeHandleState {
    /// Result already available (synchronous fast path or post-take).
    Ready(Option<Box<Result<NavMesh, BakeError>>>),
    /// Background worker pending; channel resolves to the final result.
    Pending(flume::Receiver<Result<NavMesh, BakeError>>),
}

impl BakeHandle {
    /// Construct a handle whose result is immediately available.
    pub(crate) fn ready(result: Result<NavMesh, BakeError>) -> Self {
        Self {
            state: BakeHandleState::Ready(Some(Box::new(result))),
        }
    }

    /// Construct a handle backed by a worker receiver.
    pub(crate) fn from_receiver(rx: flume::Receiver<Result<NavMesh, BakeError>>) -> Self {
        Self {
            state: BakeHandleState::Pending(rx),
        }
    }

    /// Whether the result is ready to be taken.
    pub fn is_complete(&self) -> bool {
        match &self.state {
            BakeHandleState::Ready(Some(_)) => true,
            BakeHandleState::Ready(None) => false,
            BakeHandleState::Pending(rx) => !rx.is_empty() || rx.is_disconnected(),
        }
    }

    /// Take the result if it is ready. Returns `None` while the handle is
    /// still pending or has already been consumed.
    pub fn try_take(&mut self) -> Option<Result<NavMesh, BakeError>> {
        match &mut self.state {
            BakeHandleState::Ready(slot) => slot.take().map(|result| *result),
            BakeHandleState::Pending(rx) => match rx.try_recv() {
                Ok(result) => {
                    self.state = BakeHandleState::Ready(None);
                    Some(result)
                }
                Err(flume::TryRecvError::Empty) => None,
                Err(flume::TryRecvError::Disconnected) => {
                    self.state = BakeHandleState::Ready(None);
                    Some(Err(BakeError::InternalError(
                        "bake worker thread terminated without producing a result".into(),
                    )))
                }
            },
        }
    }

    /// Block until the result is available, then consume it.
    pub fn wait(mut self) -> Result<NavMesh, BakeError> {
        match std::mem::replace(&mut self.state, BakeHandleState::Ready(None)) {
            BakeHandleState::Ready(slot) => slot.map(|result| *result).unwrap_or_else(|| {
                Err(BakeError::InternalError(
                    "bake handle consumed before completion".into(),
                ))
            }),
            BakeHandleState::Pending(rx) => rx.recv().unwrap_or_else(|_| {
                Err(BakeError::InternalError(
                    "bake worker channel disconnected".into(),
                ))
            }),
        }
    }
}

/// Collects scene geometry and bake settings, produces a [`NavMesh`].
///
/// The optional [`Self::with_progress_callback`] hook is invoked once at
/// the start of each pipeline stage and once with [`BakeStage::Complete`]
/// when the bake finishes successfully. Wrapped in `Arc` so the builder
/// remains `Clone` (the async path clones it onto a worker thread).
#[derive(Clone, Default)]
pub struct NavMeshBuilder {
    pub(crate) surfaces: Vec<BakeSurface>,
    pub(crate) obstacles: Vec<BakeObstacle>,
    pub(crate) off_mesh_links: Vec<OffMeshLink>,
    pub(crate) area_modifiers: Vec<BakeAreaModifier>,
    pub(crate) progress: Option<std::sync::Arc<BakeProgressCallback>>,
}

impl std::fmt::Debug for NavMeshBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavMeshBuilder")
            .field("surfaces", &self.surfaces)
            .field("obstacles", &self.obstacles)
            .field("off_mesh_links", &self.off_mesh_links)
            .field("area_modifiers", &self.area_modifiers)
            .field("progress", &self.progress.as_ref().map(|_| "..."))
            .finish()
    }
}

impl NavMeshBuilder {
    /// Construct an empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a surface (walkable geometry) to the bake input.
    pub fn add_surface(&mut self, surface: BakeSurface) {
        self.surfaces.push(surface);
    }

    /// Add an obstacle to the bake input.
    pub fn add_obstacle(&mut self, obstacle: BakeObstacle) {
        self.obstacles.push(obstacle);
    }

    /// Add an off-mesh link to the bake input.
    pub fn add_off_mesh_link(&mut self, link: OffMeshLink) {
        self.off_mesh_links.push(link);
    }

    /// Add a bake-time area modifier volume. Areas inside the volume are
    /// rewritten to `modifier.area` after voxelization but before region
    /// building so the resulting polygon's `area` field reflects the
    /// override.
    pub fn add_area_modifier(&mut self, modifier: BakeAreaModifier) {
        self.area_modifiers.push(modifier);
    }

    /// Collect ECS-authored [`crate::off_mesh_link::OffMeshLink`] components
    /// from `world` and append them to this builder. Useful when baking is
    /// triggered from editor or runtime code that has a live ECS world.
    pub fn add_off_mesh_links_from_world(&mut self, world: &acacia_ecs::world::World) {
        let mut collected: Vec<OffMeshLink> = Vec::new();
        world.query_each::<&OffMeshLink, ()>(|link| {
            collected.push(link.clone());
        });
        self.off_mesh_links.extend(collected);
    }

    /// Collect ECS-authored [`crate::components::NavMeshAreaModifier`]
    /// components from `world` and append them to this builder. Uses each
    /// node's `GlobalTransform3D` (when present) as the volume transform; nodes
    /// without a transform are placed at the world origin.
    pub fn add_area_modifiers_from_world(&mut self, world: &acacia_ecs::world::World) {
        use crate::components::NavMeshAreaModifier;
        use acacia_ecs::GlobalTransform3D;
        let mut collected: Vec<(NavMeshAreaModifier, Option<GlobalTransform3D>)> = Vec::new();
        world.query_each::<(&NavMeshAreaModifier, Option<&GlobalTransform3D>), ()>(
            |(modifier, transform)| {
                collected.push((modifier.clone(), transform.cloned()));
            },
        );
        for (modifier, transform) in collected {
            let (pos, rot) = match transform {
                Some(t) => (t.position, t.rotation),
                None => (Vec3::ZERO, Quat::IDENTITY),
            };
            self.area_modifiers.push(BakeAreaModifier {
                area: modifier.area,
                shape: modifier.shape,
                transform_pos: pos,
                transform_rot: rot,
            });
        }
    }

    /// Install a progress callback invoked at the start of each of the
    /// five bake pipeline stages, plus once with [`BakeStage::Complete`]
    /// when the bake finishes successfully. The callback must be
    /// `Send + Sync` so it can travel onto the worker thread used by
    /// [`Self::bake_async`].
    ///
    /// The editor typically constructs the callback as a `flume` sender
    /// that pushes [`BakeProgress`] values into a channel and polls the
    /// receiver each frame to update its bake progress bar.
    pub fn with_progress_callback(mut self, callback: BakeProgressCallback) -> Self {
        self.progress = Some(std::sync::Arc::new(callback));
        self
    }

    /// Internal helper: invoke the progress callback if one is installed.
    fn report_progress(&self, stage: BakeStage) {
        if let Some(cb) = &self.progress {
            cb(BakeProgress::for_stage(stage));
        }
    }

    /// Synchronous bake. Blocks the calling thread.
    ///
    /// Runs the five-stage Recast pipeline (voxelize -> regions -> contours
    /// -> polygons -> detail), then builds the [`NavBvh`] spatial index and
    /// returns a [`NavMesh`] ready for queries.
    pub fn bake(
        &self,
        agent_type: &AgentType,
        settings: &NavMeshBakeSettings,
    ) -> Result<NavMesh, BakeError> {
        if self.surfaces.is_empty() {
            return Err(BakeError::NoGeometry);
        }

        // Reject non-positive / non-finite voxel granularity up-front. A
        // silent clamp to 1e-3 (as the voxelizer previously did) blows up the
        // grid count for normal-sized surfaces -- a 4x4 m surface becomes
        // 4000x4000 voxels with a multi-minute bake. Returning
        // DegenerateInput surfaces the bad input to the caller immediately.
        if !settings.cell_size.is_finite() || settings.cell_size <= 0.0 {
            return Err(BakeError::DegenerateInput(format!(
                "cell_size must be positive and finite, got {}",
                settings.cell_size
            )));
        }
        if !settings.cell_height.is_finite() || settings.cell_height <= 0.0 {
            return Err(BakeError::DegenerateInput(format!(
                "cell_height must be positive and finite, got {}",
                settings.cell_height
            )));
        }

        // Stage 0: bounds resolution.
        let (bmin, bmax) = match settings.bounds {
            Some((mn, mx)) => (mn, mx),
            None => match voxelize::compute_bounds(&self.surfaces) {
                Some(b) => b,
                None => return Err(BakeError::NoGeometry),
            },
        };
        if !bmin.is_finite() || !bmax.is_finite() {
            return Err(BakeError::DegenerateInput(
                "bake bounds are non-finite".into(),
            ));
        }

        // Stage 1: voxelize + compact heightfield + obstacle carving.
        self.report_progress(BakeStage::Voxelize);
        let (heightfield, mut compact) = voxelize::voxelize(
            &self.surfaces,
            &self.obstacles,
            agent_type,
            settings,
            bmin,
            bmax,
        );

        // Stage 1.5: apply area-modifier volumes. Iterate compact spans and
        // overwrite their `area` field when the span's world position falls
        // inside one of the authored volumes. Spans flagged
        // `AREA_NOT_WALKABLE` are left untouched so impassable regions
        // remain impassable regardless of decorative overrides.
        if !self.area_modifiers.is_empty() {
            apply_area_modifiers(&mut compact, &self.area_modifiers);
        }

        // Stage 2: region building (watershed or monotone).
        self.report_progress(BakeStage::BuildRegions);
        let _region_count = region::build_regions(&mut compact, settings);

        // Stage 3: contour tracing + simplification.
        self.report_progress(BakeStage::TraceContours);
        let contours = contour::trace_contours(&compact, settings);

        // Stage 4: polygon meshing.
        self.report_progress(BakeStage::PolygonMesh);
        let poly_mesh = mesh::build_polygon_mesh(&contours, &compact, settings);

        // Stage 5: detail mesh sampling.
        self.report_progress(BakeStage::DetailMesh);
        let detail_mesh = detail::build_detail_mesh(&poly_mesh, &heightfield, settings);

        // Assemble final NavMesh.
        let bvh = NavBvh::build(&poly_mesh.polygons, &poly_mesh.vertices);
        let navmesh = NavMesh::from_baked(
            agent_type.id,
            poly_mesh.vertices,
            poly_mesh.polygons,
            poly_mesh.area_ids,
            detail_mesh.detail_vertices,
            detail_mesh.detail_triangles,
            self.off_mesh_links.clone(),
            bvh,
            (bmin, bmax),
        );

        // Report completion last so the editor knows the result is ready.
        self.report_progress(BakeStage::Complete);

        Ok(navmesh)
    }

    /// Bake one navmesh per agent type from the same input geometry.
    ///
    /// Returns one `(agent_type_id, result)` pair per agent type in input
    /// order. Surfaces, obstacles, and off-mesh links are shared across all
    /// bakes; only the agent type's radius/height/step-height/slope vary,
    /// which yields a different navmesh per type (e.g. a wider agent has
    /// fewer reachable polygons).
    pub fn bake_for_agent_types(
        &self,
        agent_types: &[AgentType],
        settings: &NavMeshBakeSettings,
    ) -> Vec<(u32, Result<NavMesh, BakeError>)> {
        let mut out = Vec::with_capacity(agent_types.len());
        for agent_type in agent_types {
            let result = self.bake(agent_type, settings);
            out.push((agent_type.id, result));
        }
        out
    }

    /// Tile-aware bake using the wrap-and-split approach: bake the full
    /// mesh via [`Self::bake`], then partition the resulting [`NavMesh`]
    /// into per-tile [`crate::tiled::NavMeshTile`] fragments and serialize
    /// each fragment to its own ATIL envelope.
    ///
    /// Wrap-and-split keeps the Recast region-building pass on the full
    /// surface, which eliminates the seam-divergence risk that per-tile
    /// native voxelization would have at tile boundaries. The cost is that
    /// the full mesh must fit in memory during the bake; for very large
    /// worlds a future enhancement may add tile-local voxelization with
    /// an overlap band.
    ///
    /// Empty tiles (no polygons after partition) are elided from the
    /// returned map so callers don't have to filter them.
    ///
    /// Returns [`BakeError::InvalidSettings`] when `tile_size` is not
    /// strictly positive and finite; propagates any error from the
    /// underlying [`Self::bake`] call otherwise.
    pub fn bake_tiled(
        &self,
        tile_size: f32,
        agent_type: &AgentType,
        settings: &NavMeshBakeSettings,
    ) -> Result<TiledBakeOutput, BakeError> {
        use crate::pathfind::astar::polygon_centroid;
        use crate::tiled::{write_tile, NavMeshTile, TileCoord};
        if !tile_size.is_finite() || tile_size <= 0.0 {
            return Err(BakeError::InvalidSettings {
                reason: format!("tile_size must be positive and finite, got {}", tile_size),
            });
        }

        // Run the existing single-mesh bake pipeline to produce the full
        // navmesh; any DegenerateInput / NoGeometry errors bubble up.
        let full_mesh = self.bake(agent_type, settings)?;

        let mut out = TiledBakeOutput {
            tiles: std::collections::HashMap::new(),
            tile_size,
        };

        // Empty mesh: hand back an empty output. This is consistent with
        // bake() returning NoGeometry up-front (so we'd never reach here),
        // but if a hypothetical bake somehow produced a zero-polygon mesh
        // we'd still want a well-defined empty result.
        if full_mesh.polygons().is_empty() {
            return Ok(out);
        }

        // Compute the set of tile coordinates that actually have polygons by
        // bucketing each polygon's centroid into a tile. This matches
        // `NavMeshTile::from_navmesh`'s "polygon belongs to whichever tile
        // its centroid lies in" rule, so we only emit tiles that will be
        // non-empty after partition. No AABB walk / EPSILON dodge needed:
        // polygon membership drives tile emission directly.
        //
        // Edge case: a polygon whose centroid lies exactly on a tile
        // boundary is assigned to the tile that owns the boundary's lower
        // edge by `TileCoord::from_world`'s `floor(x / size)` semantics
        // (matching the `[x*size, (x+1)*size)` half-open range used in
        // tile coverage everywhere else). This is consistent with
        // `from_navmesh`'s `inside_xz` predicate, so the centroid-bucketed
        // coord and the tile that ultimately keeps the polygon agree.
        let polygon_count = full_mesh.polygons().len();
        let mut coords: std::collections::HashSet<TileCoord> =
            std::collections::HashSet::with_capacity(polygon_count.min(64));
        for poly_idx in 0..polygon_count {
            let centroid = polygon_centroid(&full_mesh, poly_idx as u32);
            coords.insert(TileCoord::from_world(centroid.x, centroid.z, tile_size));
        }

        for coord in coords {
            let tile = NavMeshTile::from_navmesh(&full_mesh, coord, tile_size);
            if tile.polygon_count() == 0 {
                // Defensive: the centroid-bucketing above is exact, so this
                // path should not trip in practice. Keep the guard so a
                // hypothetical rounding mismatch between centroid math and
                // `inside_xz` cannot emit an empty tile.
                continue;
            }
            let bytes = write_tile(&tile);
            out.tiles.insert(coord, bytes);
        }

        Ok(out)
    }

    /// Async bake on a background thread.
    ///
    /// Clones the builder onto a `std::thread::spawn` worker and returns a
    /// [`BakeHandle`] backed by a `flume::bounded(1)` channel. Polling cost
    /// is one channel `try_recv` per call.
    pub fn bake_async(&self, agent_type: &AgentType, settings: &NavMeshBakeSettings) -> BakeHandle {
        // Fast path: empty input is rejected synchronously so callers can
        // observe NoGeometry without spinning up a thread.
        if self.surfaces.is_empty() {
            return BakeHandle::ready(Err(BakeError::NoGeometry));
        }
        let builder = self.clone();
        let agent = agent_type.clone();
        let settings = settings.clone();
        let (tx, rx) = flume::bounded::<Result<NavMesh, BakeError>>(1);
        std::thread::spawn(move || {
            let result = builder.bake(&agent, &settings);
            let _ = tx.send(result);
        });
        BakeHandle::from_receiver(rx)
    }
}
