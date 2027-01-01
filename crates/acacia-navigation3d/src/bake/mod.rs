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

use acacia_core::engine::{ToGlam, ToScript};
pub(crate) mod carve;
pub(crate) mod contour;
pub(crate) mod detail;
pub mod incremental;
pub(crate) mod mesh;
pub mod progress;
pub(crate) mod region;
pub(crate) mod voxelize;

mod area_modifiers;
mod collect;
mod output;
pub use collect::add_area_modifiers_from_world;
pub(crate) use collect::{
    add_sources, collect_world_into_builder, owning_surface, scene_builder, transform_source_surface,
};
pub use output::TiledBakeOutput;

pub(crate) use area_modifiers::apply_area_modifiers;
pub use incremental::rebake_region;
pub use progress::{BakeProgress, BakeProgressCallback, BakeStage};

use acacia_core::{JobHandle, Quaternion, Vector3, WorkerPool};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::NavAreaId;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::bvh::NavBvh;
use crate::nav_mesh::NavMesh3D;
use crate::obstacle::ObstacleShape3D;
use crate::off_mesh_link::OffMeshLink;
use crate::settings::NavigationBakeDefaults;
use acacia_ecs::Active;

/// The most threads async bakes run on.
const MAX_BAKE_WORKERS: usize = 4;

/// The threads [`NavMeshBuilder3D::bake_async`] bakes on. The builder is a
/// value cloned into each bake, so the pool belongs to no one builder.
static BAKE_WORKERS: WorkerPool = WorkerPool::new("acacia-navigation3d-bake", MAX_BAKE_WORKERS);

/// Input surface geometry for baking. Triangles defined by `vertices` /
/// `indices`. Optional area override applies a non-default area type to the
/// resulting polygons.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakeSurface {
    /// Triangle vertices.
    pub vertices: Vec<Vector3>,
    /// Triangle indices (3 per triangle).
    pub indices: Vec<u32>,
    /// Override area type. `None` = default Walkable.
    pub area_override: Option<NavAreaId>,
}

/// Input obstacle volume for baking. Carves the heightfield before region
/// building.
#[derive(Clone, Debug, PartialEq)]
pub struct BakeObstacle {
    /// Obstacle shape.
    pub shape: ObstacleShape3D,
    /// World-space transform (position, rotation).
    pub transform: (Vector3, Quaternion),
}

/// Shape applied by a bake-time area modifier volume.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum AreaModifierShape {
    /// Axis-aligned box volume defined by half-extents.
    Box {
        /// Half-extents along (x, y, z).
        half_extents: Vector3,
    },
    /// Spherical volume.
    Sphere {
        /// Sphere radius.
        radius: f32,
    },
}

impl Default for AreaModifierShape {
    fn default() -> Self {
        Self::Box {
            half_extents: Vector3::splat(1.0),
        }
    }
}

/// Bake-time area override applied to walkable surface cells whose world
/// position falls inside the volume.
#[derive(Clone, Debug, PartialEq)]
pub struct BakeAreaModifier {
    /// Area index to apply.
    pub area: NavAreaId,
    /// Modifier volume shape.
    pub shape: AreaModifierShape,
    /// World-space position of the volume.
    pub transform_pos: Vector3,
    /// World-space rotation of the volume.
    pub transform_rot: Quaternion,
}

impl BakeAreaModifier {
    /// Construct an axis-aligned box area modifier covering `[min, max]`.
    pub fn from_bounds(min: Vector3, max: Vector3, area: NavAreaId) -> Self {
        let lo = min.min(max);
        let hi = min.max(max);
        Self {
            area,
            shape: AreaModifierShape::Box {
                half_extents: (hi - lo) * 0.5,
            },
            transform_pos: (lo + hi) * 0.5,
            transform_rot: Quaternion::IDENTITY,
        }
    }
}

/// Bake-time parameters controlling voxelization granularity, region size,
/// and detail mesh accuracy. Defaults follow the Recast reference values.
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshBakeSettings3D {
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
    pub bounds: Option<(Vector3, Vector3)>,
    /// When `true`, both upward- and downward-facing triangles are eligible to
    /// become walkable (the slope test uses `normal.y.abs()`). This matches the
    /// original Recast behavior and is useful for input geometry whose winding
    /// is inconsistent.
    ///
    /// Defaults to `false` so that only upward-facing surfaces are walkable,
    /// matching the rule "slopes steeper than `max_slope`
    /// are non-walkable" and preventing ceilings / backward-facing quads from
    /// generating spurious walkable polygons.
    pub two_sided_surfaces: bool,
}

impl Default for NavMeshBakeSettings3D {
    fn default() -> Self {
        NavigationBakeDefaults::default().to_bake_settings()
    }
}

/// Errors produced by the baking pipeline.
#[derive(Debug, Error)]
pub enum BakeError3D {
    /// No input geometry was provided.
    #[error("no input geometry to bake")]
    NoGeometry,
    /// Input contained degenerate triangles or vertices.
    #[error("degenerate input geometry: {0}")]
    DegenerateInput(String),
    /// Caller-supplied bake settings were rejected (e.g. non-positive
    /// `tile_size` for [`NavMeshBuilder3D::bake_tiled`]).
    #[error("invalid bake settings: {reason}")]
    InvalidSettings {
        /// Human-readable explanation of which setting was rejected.
        reason: String,
    },
    /// Requested agent type is not configured.
    #[error("unknown agent type {0}")]
    UnknownAgentType(u32),
    /// Generic catch-all for internal failures.
    #[error("internal bake error: {0}")]
    InternalError(String),
}

/// Handle returned by [`NavMeshBuilder3D::bake_async`]. Polled for completion.
///
/// A cached "ready" slot is used when the caller has already taken the
/// result.
pub struct BakeHandle {
    state: BakeHandleState,
}

enum BakeHandleState {
    /// Result already available (synchronous fast path or post-take).
    Ready(Option<Box<Result<NavMesh3D, BakeError3D>>>),
    /// Background worker pending; the job resolves to the final result.
    Pending(JobHandle<Result<NavMesh3D, BakeError3D>>),
}

impl BakeHandle {
    /// Construct a handle whose result is immediately available.
    pub(crate) fn ready(result: Result<NavMesh3D, BakeError3D>) -> Self {
        Self {
            state: BakeHandleState::Ready(Some(Box::new(result))),
        }
    }

    /// Construct a handle for a bake a worker is running.
    fn pending(job: JobHandle<Result<NavMesh3D, BakeError3D>>) -> Self {
        Self {
            state: BakeHandleState::Pending(job),
        }
    }

    /// Whether the result is ready to be taken.
    pub fn is_complete(&self) -> bool {
        match &self.state {
            BakeHandleState::Ready(Some(_)) => true,
            BakeHandleState::Ready(None) => false,
            BakeHandleState::Pending(job) => job.is_finished(),
        }
    }

    /// Take the result if it is ready. Returns `None` while the handle is
    /// still pending or has already been consumed.
    pub fn try_take(&mut self) -> Option<Result<NavMesh3D, BakeError3D>> {
        if !self.is_complete() {
            return None;
        }
        match std::mem::replace(&mut self.state, BakeHandleState::Ready(None)) {
            BakeHandleState::Ready(slot) => slot.map(|result| *result),
            BakeHandleState::Pending(job) => Some(job.wait().unwrap_or_else(|_| Err(panicked()))),
        }
    }

    /// Block until the result is available, then consume it.
    pub fn wait(mut self) -> Result<NavMesh3D, BakeError3D> {
        match std::mem::replace(&mut self.state, BakeHandleState::Ready(None)) {
            BakeHandleState::Ready(slot) => slot.map(|result| *result).unwrap_or_else(|| {
                Err(BakeError3D::InternalError(
                    "bake handle consumed before completion".into(),
                ))
            }),
            BakeHandleState::Pending(job) => job.wait().unwrap_or_else(|_| Err(panicked())),
        }
    }
}

/// What a bake that panicked on its worker answers.
fn panicked() -> BakeError3D {
    BakeError3D::InternalError("bake worker panicked without producing a result".into())
}

/// Collects scene geometry and bake settings, produces a [`NavMesh3D`].
///
/// The optional [`Self::with_progress_callback`] hook is invoked once at
/// the start of each pipeline stage and once with [`BakeStage::Complete`]
/// when the bake finishes successfully. Wrapped in `Arc` so the builder
/// remains `Clone` (the async path clones it onto a worker thread).
#[derive(Clone, Default)]
pub struct NavMeshBuilder3D {
    pub(crate) surfaces: Vec<BakeSurface>,
    pub(crate) surface_agent_filters: Vec<smallvec::SmallVec<[NavAgentTypeId; 2]>>,
    pub(crate) obstacles: Vec<BakeObstacle>,
    pub(crate) off_mesh_links: Vec<OffMeshLink>,
    pub(crate) area_modifiers: Vec<BakeAreaModifier>,
    pub(crate) progress: Option<std::sync::Arc<BakeProgressCallback>>,
}

impl std::fmt::Debug for NavMeshBuilder3D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavMeshBuilder3D")
            .field("surfaces", &self.surfaces)
            .field("obstacles", &self.obstacles)
            .field("off_mesh_links", &self.off_mesh_links)
            .field("area_modifiers", &self.area_modifiers)
            .field("progress", &self.progress.as_ref().map(|_| "..."))
            .finish()
    }
}

impl NavMeshBuilder3D {
    /// Construct an empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a surface (walkable geometry) to the bake input.
    pub fn add_surface(&mut self, surface: BakeSurface) {
        self.add_filtered_surface(surface, &[]);
    }

    pub(crate) fn add_filtered_surface(&mut self, surface: BakeSurface, agents: &[NavAgentTypeId]) {
        self.surfaces.push(surface);
        self.surface_agent_filters.push(smallvec::SmallVec::from_slice(agents));
    }

    pub(crate) fn add_sources(&mut self, world: &acacia_ecs::World, root: acacia_core::Entity) {
        add_sources(world, root, self);
    }

    pub(crate) fn add_source(&mut self, source: &crate::source::NavMeshSource3D, transform: glam::Affine3A) {
        for part in &source.surfaces {
            if let Some(baked) = transform_source_surface(part, transform, None) {
                self.add_surface(baked);
            }
        }
    }

    pub(crate) fn has_surfaces_for_agent(&self, agent_id: NavAgentTypeId) -> bool {
        if self.surface_agent_filters.len() != self.surfaces.len() {
            return !self.surfaces.is_empty();
        }
        self.surfaces
            .iter()
            .zip(&self.surface_agent_filters)
            .any(|(_, ids)| ids.is_empty() || ids.contains(&agent_id))
    }

    /// Add an obstacle to the bake input.
    pub fn add_obstacle(&mut self, obstacle: BakeObstacle) {
        self.obstacles.push(obstacle);
    }

    /// Add a box obstacle centred at `center`, rotated around the Y axis.
    pub fn add_obstacle_box(&mut self, center: Vector3, half_extents: Vector3, rotation_y: f32) {
        let rotation = if rotation_y.is_finite() && rotation_y != 0.0 {
            Quat::from_axis_angle(Vec3::Y, rotation_y)
        } else {
            Quat::IDENTITY
        };
        self.add_obstacle(BakeObstacle {
            shape: ObstacleShape3D::Box { half_extents },
            transform: (center, rotation.to_script()),
        });
    }

    /// Add a vertically oriented cylinder obstacle.
    pub fn add_obstacle_cylinder(&mut self, base: Vector3, height: f32, radius: f32) {
        self.add_obstacle(BakeObstacle {
            shape: ObstacleShape3D::Cylinder { radius, height },
            transform: (base, Quaternion::IDENTITY),
        });
    }

    /// Remove all staged bake input while retaining the progress callback.
    pub fn clear(&mut self) {
        self.surfaces.clear();
        self.surface_agent_filters.clear();
        self.obstacles.clear();
        self.off_mesh_links.clear();
        self.area_modifiers.clear();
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
    pub(crate) fn add_off_mesh_links_from_world(&mut self, world: &acacia_ecs::world::World) {
        let mut collected: Vec<OffMeshLink> = Vec::new();
        world.query_each::<&OffMeshLink, Active, ()>(|link| {
            collected.push(link.clone());
        });
        self.off_mesh_links.extend(collected);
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
    pub(crate) fn with_progress_callback(mut self, callback: BakeProgressCallback) -> Self {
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
    /// returns a [`NavMesh3D`] ready for queries.
    pub(crate) fn bake(
        &self,
        agent_type: &AgentType,
        settings: &NavMeshBakeSettings3D,
    ) -> Result<NavMesh3D, BakeError3D> {
        let filtered_storage: Vec<BakeSurface>;
        let surfaces: &[BakeSurface] = if self.surface_agent_filters.len() != self.surfaces.len()
            || self.surface_agent_filters.iter().all(|ids| ids.is_empty())
        {
            &self.surfaces
        } else {
            filtered_storage = self
                .surfaces
                .iter()
                .zip(&self.surface_agent_filters)
                .filter(|(_, ids)| ids.is_empty() || ids.contains(&agent_type.id))
                .map(|(surface, _)| surface.clone())
                .collect();
            &filtered_storage
        };
        if surfaces.is_empty() {
            return Err(BakeError3D::NoGeometry);
        }

        // Reject non-positive / non-finite voxel granularity up-front. A
        // silent clamp to 1e-3 (as the voxelizer previously did) blows up the
        // grid count for normal-sized surfaces -- a 4x4 m surface becomes
        // 4000x4000 voxels with a multi-minute bake. Returning
        // DegenerateInput surfaces the bad input to the caller immediately.
        if !settings.cell_size.is_finite() || settings.cell_size <= 0.0 {
            return Err(BakeError3D::DegenerateInput(format!(
                "cell_size must be positive and finite, got {}",
                settings.cell_size
            )));
        }
        if !settings.cell_height.is_finite() || settings.cell_height <= 0.0 {
            return Err(BakeError3D::DegenerateInput(format!(
                "cell_height must be positive and finite, got {}",
                settings.cell_height
            )));
        }

        // Stage 0: bounds resolution.
        let (bmin, bmax) = match settings.bounds {
            Some(bounds) => bounds.to_glam(),
            None => match voxelize::compute_bounds(surfaces) {
                Some(b) => b,
                None => return Err(BakeError3D::NoGeometry),
            },
        };
        if !bmin.is_finite() || !bmax.is_finite() {
            return Err(BakeError3D::DegenerateInput("bake bounds are non-finite".into()));
        }

        // Stage 1: voxelize + compact heightfield + obstacle carving.
        self.report_progress(BakeStage::Voxelize);
        let (heightfield, mut compact) =
            voxelize::voxelize(surfaces, &self.obstacles, agent_type, settings, bmin, bmax);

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

        // Assemble final NavMesh3D.
        let bvh = NavBvh::build(&poly_mesh.polygons, &poly_mesh.vertices);
        let nav_mesh = NavMesh3D::from_baked(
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

        Ok(nav_mesh)
    }

    /// Bake one navmesh per agent type from the same input geometry.
    ///
    /// Returns one `(agent_type_id, result)` pair per agent type in input
    /// order. Surfaces, obstacles, and off-mesh links are shared across all
    /// bakes; only the agent type's radius/height/step-height/slope vary,
    /// which yields a different navmesh per type (e.g. a wider agent has
    /// fewer reachable polygons).
    pub(crate) fn bake_for_agent_types(
        &self,
        agent_types: &[AgentType],
        settings: &NavMeshBakeSettings3D,
    ) -> Vec<(NavAgentTypeId, Result<NavMesh3D, BakeError3D>)> {
        let mut out = Vec::with_capacity(agent_types.len());
        for agent_type in agent_types {
            let result = self.bake(agent_type, settings);
            out.push((agent_type.id, result));
        }
        out
    }

    /// Tile-aware bake using the wrap-and-split approach: bake the full
    /// mesh via [`Self::bake`], then partition the resulting [`NavMesh3D`]
    /// into per-tile [`crate::tiled::format::NavMeshTile`] fragments and serialize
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
    /// Returns [`BakeError3D::InvalidSettings`] when `tile_size` is not
    /// strictly positive and finite; propagates any error from the
    /// underlying [`Self::bake`] call otherwise.
    pub(crate) fn bake_tiled(
        &self,
        tile_size: f32,
        agent_type: &AgentType,
        settings: &NavMeshBakeSettings3D,
    ) -> Result<TiledBakeOutput, BakeError3D> {
        use crate::pathfind::astar::polygon_centroid;
        use crate::tiled::{
            TileCoord,
            format::{NavMeshTile, write_tile},
        };
        if !tile_size.is_finite() || tile_size <= 0.0 {
            return Err(BakeError3D::InvalidSettings {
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
        // `NavMeshTile::from_nav_mesh`'s "polygon belongs to whichever tile
        // its centroid lies in" rule, so we only emit tiles that will be
        // non-empty after partition. No AABB walk / EPSILON dodge needed:
        // polygon membership drives tile emission directly.
        //
        // Edge case: a polygon whose centroid lies exactly on a tile
        // boundary is assigned to the tile that owns the boundary's lower
        // edge by `TileCoord::from_world`'s `floor(x / size)` semantics
        // (matching the `[x*size, (x+1)*size)` half-open range used in
        // tile coverage everywhere else). This is consistent with
        // `from_nav_mesh`'s `inside_xz` predicate, so the centroid-bucketed
        // coord and the tile that ultimately keeps the polygon agree.
        let polygon_count = full_mesh.polygons().len();
        let mut coords: std::collections::HashSet<TileCoord> =
            std::collections::HashSet::with_capacity(polygon_count.min(64));
        for poly_idx in 0..polygon_count {
            let centroid = polygon_centroid(&full_mesh, poly_idx as u32);
            coords.insert(TileCoord::from_world(centroid.x, centroid.z, tile_size));
        }

        for coord in coords {
            let tile = NavMeshTile::from_nav_mesh(&full_mesh, coord, tile_size);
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
    /// Clones the builder onto one of a few shared bake threads and returns
    /// a [`BakeHandle`] that polls without blocking. With no thread to run
    /// on, the bake runs here and the handle holds its result.
    pub(crate) fn bake_async(&self, agent_type: &AgentType, settings: &NavMeshBakeSettings3D) -> BakeHandle {
        // Fast path: empty input is rejected synchronously so callers can
        // observe NoGeometry without spinning up a thread.
        if !self.has_surfaces_for_agent(agent_type.id) {
            return BakeHandle::ready(Err(BakeError3D::NoGeometry));
        }
        let builder = self.clone();
        let agent = agent_type.clone();
        let bake_settings = settings.clone();
        let job = BAKE_WORKERS.spawn(move || {
            let result = builder.bake(&agent, &bake_settings);
            // Drop the cloned builder (and its progress callback Arc) before
            // publishing the result so observers that see completion observe
            // the callback released too.
            drop(builder);
            result
        });
        match job {
            Some(job) => BakeHandle::pending(job),
            None => BakeHandle::ready(self.bake(agent_type, settings)),
        }
    }
}

#[cfg(test)]
#[path = "../tests/bake/builder/mod.rs"]
mod tests;
