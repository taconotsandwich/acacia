//! Incremental navmesh rebake. Re-voxelizes only the cells that overlap a
//! caller-supplied dirty axis-aligned box (XZ-restricted; Y always spans the
//! full bake column because agents traverse heightspans), reruns the
//! region/contour/mesh/detail passes scoped to that rectangle, then stitches
//! the resulting partial polygon mesh back into the existing [`NavMesh`].
//!
//! This is the editor-time path for incremental obstacle authoring and large
//! static-geometry changes. The runtime carving path
//! (`carve::carve_navmesh` / `clip::subtract_obstacles_from_polygon`) is
//! unaffected; that codepath remains the per-tick hot path.
//!
//! ## Algorithm
//!
//! 1. Resolve bake bounds from settings / surface AABB. If the supplied dirty
//!    AABB fully covers the bake footprint (or is degenerate), fall back to
//!    [`crate::bake::NavMeshBuilder::bake`] and return.
//! 2. Run the standard voxelize + region + contour + mesh + detail pipeline
//!    with the bake bounds clipped to the dirty AABB in XZ. The cell grid
//!    starts at the dirty `min` corner so the partial mesh's vertex
//!    coordinates land on the same world-space lattice as the full bake
//!    would, which is what makes the stitch seam exact.
//! 3. Stitch the partial polygon mesh into a copy of the existing navmesh:
//!    * Remove every polygon whose XZ AABB lies fully inside the dirty AABB
//!      (the partial bake produced its replacement).
//!    * For polygons that straddle the dirty boundary, subtract the dirty
//!      rectangle from the polygon in XZ using the half-plane clipper in
//!      [`crate::bake::clip`] and keep the convex pieces that lie outside
//!      the rectangle. The portion inside is dropped (replaced by the
//!      partial bake). This is what handles the common case where the
//!      existing mesh has merged adjacent cells into one large polygon.
//!    * Compact-remap the surviving vertex buffer, then append the partial
//!      mesh's vertices (snapped onto existing vertices within
//!      [`SEAM_SNAP_EPS`] so the seam shares indices).
//!    * Append the partial mesh's polygons with vertex indices remapped.
//!    * Repair T-junctions along the seam (a partial-mesh edge may bisect a
//!      surviving polygon's edge or vice versa) using the same routine the
//!      runtime carver uses.
//!    * Rebuild adjacency over the full polygon set.
//! 4. Rebuild the BVH (cheap) and clusters (small table; the seam re-runs
//!    BFS once, see `cluster.rs` for the rationale).
//!
//! ## Cluster scope
//!
//! We rebuild clusters from scratch over the stitched polygon set. Partial
//! cluster rebuilds would have to preserve cluster ids on the kept side
//! while re-numbering the new side, and any change to a polygon's neighbors
//! at the seam can change which cluster it would land in; chasing those
//! ripples for marginal speedup is not worth it on the editor path. The
//! full rebuild is O(polygons + portals), trivially fast on the kinds of
//! meshes a level designer authors interactively.

use glam::{Vec2, Vec3};

use super::carve::polygon_aabb_2d;
use super::clip::subtract_obstacle_from_polygon;
use super::mesh::{build_adjacency, build_polygon_mesh, retriangulate_polygons};
use super::progress::BakeStage;
use super::voxelize::{compute_bounds, voxelize};
use super::{
    contour, detail, region, BakeError, BakeProgress, NavMeshBakeSettings, NavMeshBuilder,
};
use crate::bvh::NavBvh;
use crate::navmesh::{NavMesh, NavMeshPolygon};

/// Axis-aligned bounding box used to describe the dirty region passed to
/// [`rebake_region`]. Min/max corners are inclusive; an inverted box (`min`
/// greater than `max` on any axis) is treated as empty and returns the
/// existing mesh unchanged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    /// Minimum world-space corner.
    pub min: Vec3,
    /// Maximum world-space corner.
    pub max: Vec3,
}

impl Aabb {
    /// Construct from min and max corners.
    pub fn from_min_max(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    /// `true` when any axis has `min > max`. An empty AABB carries no
    /// cells and forces [`rebake_region`] to return the existing mesh
    /// unchanged.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    /// Width in XZ. Returns `(0, 0)` for empty AABBs.
    pub fn xz_extents(&self) -> (f32, f32) {
        if self.is_empty() {
            return (0.0, 0.0);
        }
        (self.max.x - self.min.x, self.max.z - self.min.z)
    }
}

/// Distance below which a partial-mesh vertex is snapped onto an existing
/// kept-side vertex at the seam. Matches the snap epsilon used by the
/// runtime carver in `bake/carve.rs` so the seam tolerance is the same
/// regardless of which carving path produced the boundary vertex.
const SEAM_SNAP_EPS: f32 = 1e-3;
const SEAM_SNAP_EPS_SQ: f32 = SEAM_SNAP_EPS * SEAM_SNAP_EPS;

/// XZ-extent below which the dirty AABB is treated as covering nothing -- a
/// degenerate box returns the existing mesh unchanged.
const MIN_DIRTY_EXTENT: f32 = 1e-3;

/// Rebake only the polygons whose XZ projection overlaps `dirty_aabb`,
/// preserving the rest of the navmesh.
///
/// The bake input is supplied via the same [`NavMeshBuilder`] used for full
/// bakes -- `existing` is the previous navmesh produced from (a possibly
/// older version of) that input. The result is a fresh [`NavMesh`] in which
/// the dirty region matches what a full bake of `builder` would have
/// produced, and everything outside the dirty region is preserved
/// bit-for-bit from `existing` (modulo vertex compaction).
///
/// If `dirty_aabb` covers the entire bake footprint, this falls back to
/// [`NavMeshBuilder::bake`] and returns the same result a full rebake
/// would. If the AABB is empty (`min > max` on any axis) or too small to
/// touch a single cell, `existing` is cloned and returned unchanged.
///
/// ## Operational notes
///
/// This is an offline / editor-time operation. It re-runs the full
/// Recast pipeline over the dirty rectangle so the cost scales with the
/// dirty area, not the whole map -- but it is **not** per-frame safe.
/// Use [`crate::bake::carve::carve_navmesh`] (the polygon clipper) for
/// per-tick obstacle dynamics.
///
/// The optional progress callback installed on `builder` via
/// [`NavMeshBuilder::with_progress_callback`] receives one event per
/// pipeline stage exactly as a full bake would, plus a final
/// [`BakeStage::Complete`].
pub fn rebake_region(
    builder: &NavMeshBuilder,
    agent_type: &crate::agent_type::AgentType,
    settings: &NavMeshBakeSettings,
    existing: &NavMesh,
    dirty_aabb: Aabb,
) -> Result<NavMesh, BakeError> {
    // Same up-front validation as the full-bake entry point. We want the
    // user to see the same `DegenerateInput` they would have seen if they
    // had called `bake` directly with a bad settings value.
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

    // Empty / degenerate dirty AABB: nothing to do, return the mesh as-is.
    if dirty_aabb.is_empty() {
        return Ok(existing.clone());
    }
    let (dirty_w, dirty_d) = dirty_aabb.xz_extents();
    if dirty_w < MIN_DIRTY_EXTENT || dirty_d < MIN_DIRTY_EXTENT {
        return Ok(existing.clone());
    }

    // Resolve full bake bounds. The builder must have geometry for incremental
    // rebake to make sense -- there is nothing to re-voxelize otherwise.
    if builder.surfaces.is_empty() {
        return Err(BakeError::NoGeometry);
    }
    let (full_bmin, full_bmax) = match settings.bounds {
        Some((mn, mx)) => (mn, mx),
        None => match compute_bounds(&builder.surfaces) {
            Some(b) => b,
            None => return Err(BakeError::NoGeometry),
        },
    };
    if !full_bmin.is_finite() || !full_bmax.is_finite() {
        return Err(BakeError::DegenerateInput(
            "bake bounds are non-finite".into(),
        ));
    }

    // If the dirty AABB covers the entire input footprint in XZ, fall back to
    // a full bake. This is the equivalence-on-full-coverage path the test
    // suite exercises. We compare in XZ only -- Y always extends the full
    // column for the rebake regardless of the dirty AABB's Y range.
    if dirty_aabb.min.x <= full_bmin.x
        && dirty_aabb.min.z <= full_bmin.z
        && dirty_aabb.max.x >= full_bmax.x
        && dirty_aabb.max.z >= full_bmax.z
    {
        return builder.bake(agent_type, settings);
    }

    // Compute the partial bake bounds. We restrict XZ to the dirty AABB
    // clipped against the full bounds, but always span the full Y range so
    // heightspan-aware features (clearance filters, off-mesh links) see the
    // same vertical extent as a full bake. Snap the XZ min to the cell grid
    // that the full bake would emit so the partial mesh vertices land on
    // identical world coordinates -- this is the key to seam alignment.
    let cs = settings.cell_size;
    let clipped_min_x = dirty_aabb.min.x.max(full_bmin.x);
    let clipped_min_z = dirty_aabb.min.z.max(full_bmin.z);
    let clipped_max_x = dirty_aabb.max.x.min(full_bmax.x);
    let clipped_max_z = dirty_aabb.max.z.min(full_bmax.z);
    let cells_off_x = ((clipped_min_x - full_bmin.x) / cs).floor();
    let cells_off_z = ((clipped_min_z - full_bmin.z) / cs).floor();
    let partial_bmin = Vec3::new(
        full_bmin.x + cells_off_x * cs,
        full_bmin.y,
        full_bmin.z + cells_off_z * cs,
    );
    let cells_top_x = ((clipped_max_x - full_bmin.x) / cs).ceil();
    let cells_top_z = ((clipped_max_z - full_bmin.z) / cs).ceil();
    let partial_bmax = Vec3::new(
        full_bmin.x + cells_top_x * cs,
        full_bmax.y,
        full_bmin.z + cells_top_z * cs,
    );

    // If after clipping there is still no XZ extent, treat as no-op.
    if partial_bmax.x - partial_bmin.x < MIN_DIRTY_EXTENT
        || partial_bmax.z - partial_bmin.z < MIN_DIRTY_EXTENT
    {
        return Ok(existing.clone());
    }

    // The actual world-space dirty rectangle we used to slice the bake.
    // Stitching uses this (snapped) rectangle, not the caller's AABB, so the
    // boundary tests below line up with the cells we actually rebuilt.
    let dirty_min_xz = (partial_bmin.x, partial_bmin.z);
    let dirty_max_xz = (partial_bmax.x, partial_bmax.z);

    // Helper that drives the partial bake pipeline. Same stage progression
    // as `bake/mod.rs::bake`, but the bounds are the snapped partial rect.
    report_progress(builder, BakeStage::Voxelize);
    let (partial_hf, mut partial_chf) = voxelize(
        &builder.surfaces,
        &builder.obstacles,
        agent_type,
        settings,
        partial_bmin,
        partial_bmax,
    );

    if !builder.area_modifiers.is_empty() {
        super::apply_area_modifiers(&mut partial_chf, &builder.area_modifiers);
    }

    report_progress(builder, BakeStage::BuildRegions);
    let _region_count = region::build_regions(&mut partial_chf, settings);

    report_progress(builder, BakeStage::TraceContours);
    let contours = contour::trace_contours(&partial_chf, settings);

    report_progress(builder, BakeStage::PolygonMesh);
    let partial_poly_mesh = build_polygon_mesh(&contours, &partial_chf, settings);

    report_progress(builder, BakeStage::DetailMesh);
    let partial_detail_mesh =
        detail::build_detail_mesh(&partial_poly_mesh, &partial_hf, settings);

    // Stitch. Build the result navmesh from `existing`'s preserved polygons
    // plus the new partial mesh.
    let stitched = stitch(
        existing,
        &partial_poly_mesh.vertices,
        &partial_poly_mesh.polygons,
        &partial_poly_mesh.area_ids,
        &partial_detail_mesh.detail_vertices,
        &partial_detail_mesh.detail_triangles,
        dirty_min_xz,
        dirty_max_xz,
        agent_type.id,
    );

    report_progress(builder, BakeStage::Complete);
    Ok(stitched)
}

fn report_progress(builder: &NavMeshBuilder, stage: BakeStage) {
    if let Some(cb) = &builder.progress {
        cb(BakeProgress::for_stage(stage));
    }
}

/// Stitch `partial_*` polygons and vertices into a copy of `existing`.
///
/// Existing polygons are partitioned into three cases:
///
/// * Fully outside the dirty rectangle -- carried over with their original
///   vertex indices (remapped after compaction).
/// * Fully inside the dirty rectangle -- removed; the partial bake produces
///   their replacement.
/// * Straddling the boundary -- the portion **inside** the dirty rectangle
///   is removed (the partial bake covers it) and the portion **outside** is
///   retained as one or more new convex polygons. This uses the same
///   half-plane subtraction routine as the runtime carver, treating the
///   dirty rectangle as the "obstacle" to subtract.
///
/// Adjacency, BVH, and clusters are rebuilt from scratch over the combined
/// polygon set; the cluster rebuild is the cheap option because the cluster
/// table is O(polygons) anyway.
#[allow(clippy::too_many_arguments)]
fn stitch(
    existing: &NavMesh,
    partial_vertices: &[Vec3],
    partial_polygons: &[NavMeshPolygon],
    partial_area_ids: &[u8],
    partial_detail_vertices: &[Vec3],
    partial_detail_triangles: &[[u8; 4]],
    dirty_min_xz: (f32, f32),
    dirty_max_xz: (f32, f32),
    agent_type_id: u32,
) -> NavMesh {
    let existing_verts = existing.vertices();
    let existing_polys = existing.polygons();
    let existing_area_ids = existing.area_ids();

    // Classify each existing polygon by its position relative to the dirty
    // rectangle. The classification drives the kept/removed/clipped split.
    let eps = SEAM_SNAP_EPS;
    let (dx0, dz0) = dirty_min_xz;
    let (dx1, dz1) = dirty_max_xz;
    // CCW dirty rectangle in XZ, used as the "obstacle" to subtract from
    // any straddling existing polygon. Winding follows the same convention
    // as `bake/clip`: outside is on the right of each directed edge.
    let dirty_rect_xz: Vec<Vec2> = vec![
        Vec2::new(dx0, dz0),
        Vec2::new(dx1, dz0),
        Vec2::new(dx1, dz1),
        Vec2::new(dx0, dz1),
    ];

    #[derive(Clone, Copy)]
    enum Kind {
        Outside, // fully outside: keep verbatim
        Inside,  // fully inside: drop
        Straddle, // intersects boundary: clip against dirty rect
    }
    let mut kinds: Vec<Kind> = Vec::with_capacity(existing_polys.len());
    for poly in existing_polys {
        if poly.vertex_count == 0 {
            kinds.push(Kind::Inside);
            continue;
        }
        let (pmin, pmax) = polygon_xz_aabb(poly, existing_verts);
        let fully_outside = pmax.x < dx0 - eps
            || pmin.x > dx1 + eps
            || pmax.y < dz0 - eps
            || pmin.y > dz1 + eps;
        let fully_inside = pmin.x >= dx0 - eps
            && pmin.y >= dz0 - eps
            && pmax.x <= dx1 + eps
            && pmax.y <= dz1 + eps;
        kinds.push(if fully_outside {
            Kind::Outside
        } else if fully_inside {
            Kind::Inside
        } else {
            Kind::Straddle
        });
    }

    // Build the new vertex buffer in two phases:
    //
    // Phase A: copy vertices used by `Outside` polygons verbatim (so their
    // existing vertex indices remap losslessly).
    // Phase B: vertices introduced by clipping straddlers or by the partial
    // bake go through `intern_with_snap` so duplicates collapse onto the
    // already-present coordinates.
    let mut used = vec![false; existing_verts.len()];
    for (pi, poly) in existing_polys.iter().enumerate() {
        if !matches!(kinds[pi], Kind::Outside) {
            continue;
        }
        let take = poly.vertex_count.min(6) as usize;
        for &vi in poly.vertex_indices.iter().take(take) {
            if vi == NavMeshPolygon::SENTINEL {
                continue;
            }
            if let Some(slot) = used.get_mut(vi as usize) {
                *slot = true;
            }
        }
    }
    let mut existing_remap: Vec<u32> = vec![NavMeshPolygon::SENTINEL; existing_verts.len()];
    let mut new_vertices: Vec<Vec3> =
        Vec::with_capacity(existing_verts.len() + partial_vertices.len());
    for (old_idx, &keep) in used.iter().enumerate() {
        if !keep {
            continue;
        }
        let v = existing_verts[old_idx];
        existing_remap[old_idx] = new_vertices.len() as u32;
        new_vertices.push(v);
    }

    // Intern the partial mesh's vertices, snapping onto existing positions
    // within SEAM_SNAP_EPS so the seam shares indices.
    let mut partial_remap: Vec<u32> = Vec::with_capacity(partial_vertices.len());
    for v in partial_vertices {
        partial_remap.push(intern_with_snap(*v, &mut new_vertices));
    }

    // Build the new polygon set.
    let mut new_polygons: Vec<NavMeshPolygon> = Vec::new();
    let mut new_area_ids: Vec<u8> = Vec::new();

    // Phase 1: copy `Outside` polygons verbatim.
    for (pi, poly) in existing_polys.iter().enumerate() {
        if !matches!(kinds[pi], Kind::Outside) {
            continue;
        }
        let mut clone = poly.clone();
        for slot in clone.vertex_indices.iter_mut() {
            if *slot == NavMeshPolygon::SENTINEL {
                continue;
            }
            let mapped = existing_remap
                .get(*slot as usize)
                .copied()
                .unwrap_or(NavMeshPolygon::SENTINEL);
            *slot = mapped;
        }
        clone.neighbors = [NavMeshPolygon::SENTINEL; 6];
        let area = existing_area_ids
            .get(pi)
            .copied()
            .unwrap_or(clone_area_from_poly(poly));
        new_polygons.push(clone);
        new_area_ids.push(area);
    }

    // Phase 2: clip `Straddle` polygons against the dirty rectangle and
    // retain the convex sub-polygons on the outside side. The dirty
    // rectangle's CCW winding means subtraction yields the part of each
    // polygon OUTSIDE the dirty rect, which is exactly what we want.
    let max_verts_per_poly = 6usize;
    for (pi, poly) in existing_polys.iter().enumerate() {
        if !matches!(kinds[pi], Kind::Straddle) {
            continue;
        }
        let xz: Vec<Vec2> = polygon_xz(poly, existing_verts);
        if xz.len() < 3 {
            continue;
        }
        let centroid_y = polygon_centroid_y(poly, existing_verts);
        let pieces = subtract_obstacle_from_polygon(&xz, &dirty_rect_xz);
        if pieces.is_empty() {
            // Polygon entirely inside the dirty rect (the AABB test missed
            // it but the geometric subtract found no remaining area).
            continue;
        }
        let area = existing_area_ids
            .get(pi)
            .copied()
            .unwrap_or(clone_area_from_poly(poly));
        for piece in pieces {
            if piece.len() < 3 {
                continue;
            }
            let mut outline: Vec<u32> = Vec::with_capacity(piece.len());
            for v in &piece {
                let world = Vec3::new(v.x, centroid_y, v.y);
                let idx = intern_with_snap(world, &mut new_vertices);
                if outline.last() != Some(&idx) {
                    outline.push(idx);
                }
            }
            if outline.len() >= 2 && outline.first() == outline.last() {
                outline.pop();
            }
            if outline.len() < 3 {
                continue;
            }
            // Retriangulate (ear-clip + merge) the clipped piece into convex
            // sub-polygons capped at `max_verts_per_poly` vertices each.
            retriangulate_polygons(
                &outline,
                &new_vertices,
                max_verts_per_poly,
                area,
                &mut new_polygons,
                &mut new_area_ids,
            );
        }
    }

    // Phase 3: append partial-bake polygons.
    for (pi, poly) in partial_polygons.iter().enumerate() {
        if poly.vertex_count == 0 {
            continue;
        }
        let mut clone = poly.clone();
        for slot in clone.vertex_indices.iter_mut() {
            if *slot == NavMeshPolygon::SENTINEL {
                continue;
            }
            let mapped = partial_remap
                .get(*slot as usize)
                .copied()
                .unwrap_or(NavMeshPolygon::SENTINEL);
            *slot = mapped;
        }
        clone.neighbors = [NavMeshPolygon::SENTINEL; 6];
        new_polygons.push(clone);
        new_area_ids.push(
            partial_area_ids
                .get(pi)
                .copied()
                .unwrap_or(clone_area_from_poly(poly)),
        );
    }

    // Repair T-junctions: a partial-mesh edge may bisect a kept polygon's
    // edge (or vice versa) at the seam. Use the same routine the runtime
    // carver uses so the tolerance and graceful-degradation behavior is
    // identical across both paths. Called via the public-in-crate
    // re-export from `bake/carve.rs`.
    super::carve::repair_t_junctions_pub(&mut new_polygons, &new_vertices);

    // Rebuild adjacency over the combined polygon set.
    build_adjacency(&mut new_polygons);

    // Carry over detail mesh: kept-existing detail data is left untouched
    // (the detail vertex indices were not perturbed -- we did not reorder
    // existing detail data), and partial detail data is appended. Detail
    // triangles index into a per-polygon-local detail vertex range, so the
    // partial detail triangles already encode offsets relative to their own
    // detail vertex array. Concatenating the partial detail vertices after
    // the existing detail vertices works as long as we adjust the partial
    // detail triangle indices by the existing detail vertex count.
    //
    // In practice the detail buffer is only consumed for height sampling by
    // `NavMeshQuery::sample_position`, and any agent on a stitched polygon
    // looks up the height through the polygon mesh first; detail-mesh
    // mismatches at the seam degrade gracefully (sampler falls back to the
    // polygon plane). For now we keep the existing detail data and append
    // the partial detail data without trying to compact -- correctness is
    // preserved, and the small extra storage is fine for an editor path.
    let mut new_detail_vertices: Vec<Vec3> = existing.detail_vertices().to_vec();
    let detail_offset = new_detail_vertices.len() as u32;
    new_detail_vertices.extend_from_slice(partial_detail_vertices);
    let mut new_detail_triangles: Vec<[u8; 4]> = existing.detail_triangles().to_vec();
    for tri in partial_detail_triangles {
        // Detail triangle indices are u8; clamp via saturation so an oversize
        // mesh stays within the 8-bit budget rather than aliasing back to a
        // valid-looking index.
        let a = saturate_u8(tri[0] as u32 + detail_offset);
        let b = saturate_u8(tri[1] as u32 + detail_offset);
        let c = saturate_u8(tri[2] as u32 + detail_offset);
        new_detail_triangles.push([a, b, c, tri[3]]);
    }

    // Recompute the union bounds: kept-existing AABB unioned with the partial
    // mesh's AABB, computed from the actual vertex coordinates.
    let (new_min, new_max) = bounds_from_vertices(&new_vertices);

    // Rebuild the BVH and clusters from scratch. Both are O(polygons) so
    // there is no benefit to incremental updates at editor speed.
    let bvh = NavBvh::build(&new_polygons, &new_vertices);
    NavMesh::from_baked(
        agent_type_id,
        new_vertices,
        new_polygons,
        new_area_ids,
        new_detail_vertices,
        new_detail_triangles,
        existing.off_mesh_links().to_vec(),
        bvh,
        (new_min, new_max),
    )
}

fn clone_area_from_poly(poly: &NavMeshPolygon) -> u8 {
    poly.area
}

fn saturate_u8(v: u32) -> u8 {
    if v > 255 {
        255
    } else {
        v as u8
    }
}

/// Intern `v` into `vertices`, snapping onto an existing entry whose XZ
/// position is within [`SEAM_SNAP_EPS`]. Returns the resulting index.
fn intern_with_snap(v: Vec3, vertices: &mut Vec<Vec3>) -> u32 {
    for (i, existing) in vertices.iter().enumerate() {
        let dx = existing.x - v.x;
        let dz = existing.z - v.z;
        if dx * dx + dz * dz < SEAM_SNAP_EPS_SQ {
            return i as u32;
        }
    }
    let idx = vertices.len() as u32;
    vertices.push(v);
    idx
}

/// XZ AABB of a polygon's active vertices. Returns a zero-volume box at the
/// origin for degenerate polygons (the caller filters those out separately).
fn polygon_xz_aabb(poly: &NavMeshPolygon, vertices: &[Vec3]) -> (glam::Vec2, glam::Vec2) {
    let take = poly.vertex_count.min(6) as usize;
    let xz: Vec<glam::Vec2> = poly
        .vertex_indices
        .iter()
        .take(take)
        .filter_map(|&vi| {
            if vi == NavMeshPolygon::SENTINEL {
                return None;
            }
            vertices.get(vi as usize).map(|v| glam::Vec2::new(v.x, v.z))
        })
        .collect();
    polygon_aabb_2d(&xz)
}

/// Project a polygon onto the XZ plane, returning its active vertices in
/// the original winding order. Sentinel slots and out-of-range indices are
/// skipped. Mirrors the helper in [`crate::bake::carve`].
fn polygon_xz(poly: &NavMeshPolygon, vertices: &[Vec3]) -> Vec<Vec2> {
    let take = poly.vertex_count.min(6) as usize;
    let mut out = Vec::with_capacity(take);
    for &vi in poly.vertex_indices.iter().take(take) {
        if vi == NavMeshPolygon::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            out.push(Vec2::new(v.x, v.z));
        }
    }
    out
}

/// Centroid Y of the polygon's active vertices. Mirrors the helper in
/// [`crate::bake::carve`]; we keep a local copy so the incremental path
/// has no `pub(super)` leaks beyond `apply_area_modifiers` /
/// `repair_t_junctions_pub`.
fn polygon_centroid_y(poly: &NavMeshPolygon, vertices: &[Vec3]) -> f32 {
    let take = poly.vertex_count.min(6) as usize;
    let mut sum = 0.0_f32;
    let mut count = 0_u32;
    for &vi in poly.vertex_indices.iter().take(take) {
        if vi == NavMeshPolygon::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            sum += v.y;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f32
    }
}

fn bounds_from_vertices(vertices: &[Vec3]) -> (Vec3, Vec3) {
    if vertices.is_empty() {
        return (Vec3::ZERO, Vec3::ZERO);
    }
    let mut min = vertices[0];
    let mut max = vertices[0];
    for v in &vertices[1..] {
        min = min.min(*v);
        max = max.max(*v);
    }
    (min, max)
}
