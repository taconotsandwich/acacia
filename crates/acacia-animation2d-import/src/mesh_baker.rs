//! Native sprite-to-mesh silhouette contour extraction, constrained Delaunay
//! triangulation, and smooth inverse-distance bone auto-weighting.

use acacia_animation2d::skeleton::{
    MAX_ATTACHMENT_INDICES_2D, MAX_ATTACHMENT_VERTICES_2D, MAX_BONE_INFLUENCES_PER_VERTEX_2D,
};
use acacia_core::{SkinInfluence, SkinInfluences};
use glam::{Affine2, Vec2};

#[path = "mesh_baker/cdt.rs"]
mod cdt;
use cdt::triangulate_island_cdt;

/// Minimum non-zero `interior_grid_spacing` in pixels accepted by [`bake_sprite_mesh`].
pub const MIN_INTERIOR_GRID_SPACING: f32 = 0.5;
/// Maximum sprite width or height in pixels accepted by [`bake_sprite_mesh`].
pub const MAX_MESH_BAKE_DIMENSION: u32 = 4_096;
/// Maximum raw marching-squares boundary segments accepted before aborting a noisy bake.
pub const MAX_CONTOUR_POINTS_2D: usize = 262_144;

/// Configuration for [`bake_sprite_mesh`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteMeshBakeOptions {
    /// Minimum alpha value (`1..=255`) treated as opaque.
    pub alpha_threshold: u8,
    /// Ramer-Douglas-Peucker simplification tolerance in pixels (`>= 0.0`).
    pub simplify_tolerance: f32,
    /// Outward contour expansion in pixels (`>= 0.0`) to prevent silhouette clipping.
    pub outline_padding: f32,
    /// Optional interior Steiner vertex grid spacing in pixels (`0.0` disables interior points).
    pub interior_grid_spacing: f32,
    /// Pixels per world unit (`> 0.0`).
    pub pixels_per_unit: f32,
    /// Normalized pivot in `[0..1]` (`(0.5, 0.5)` centers the sprite at the origin; Y-up).
    pub pivot: Vec2,
    /// Maximum allowed output vertex count (clamped to `MAX_ATTACHMENT_VERTICES_2D`).
    pub max_vertices: usize,
}

impl Default for SpriteMeshBakeOptions {
    fn default() -> Self {
        Self {
            alpha_threshold: 16,
            simplify_tolerance: 1.5,
            outline_padding: 1.0,
            interior_grid_spacing: 0.0,
            pixels_per_unit: 1.0,
            pivot: Vec2::splat(0.5),
            max_vertices: 512,
        }
    }
}

/// Triangulated 2D sprite mesh ready for `MeshAttachment2D` or sprite rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct BakedSpriteMesh2D {
    pub vertices: Vec<Vec2>,
    pub uvs: Vec<Vec2>,
    pub indices: Vec<u16>,
    pub hull_vertex_count: u16,
}

/// One bone segment in mesh-local 2D space for [`compute_auto_bone_weights`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoneSegment2D {
    pub bone_index: u16,
    pub start: Vec2,
    pub end: Vec2,
    /// Falloff radius (`<= 0.0` derives `max(length, 1.0) * 0.5`).
    pub radius: f32,
}

/// Failure during sprite mesh baking or automatic bone weighting.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MeshBakeError {
    #[error("sprite dimensions must be non-zero, got {width}x{height}")]
    ZeroDimensions { width: u32, height: u32 },
    #[error("sprite dimensions {width}x{height} exceed maximum {max_dimension}x{max_dimension}")]
    ImageTooLarge {
        width: u32,
        height: u32,
        max_dimension: u32,
    },
    #[error("RGBA buffer length {actual} does not match {width}x{height}x4 = {expected}")]
    BufferLengthMismatch {
        actual: usize,
        width: u32,
        height: u32,
        expected: usize,
    },
    #[error("invalid mesh bake option `{field}`: {reason}")]
    InvalidOption { field: &'static str, reason: &'static str },
    #[error("no opaque pixels found above alpha threshold {threshold}")]
    EmptySilhouette { threshold: u8 },
    #[error("sprite silhouette contour segment count {count} exceeds limit {limit}")]
    TooManyContourPoints { count: usize, limit: usize },
    #[error("baked mesh vertex count {count} exceeds limit {limit}")]
    TooManyVertices { count: usize, limit: usize },
    #[error("polygon triangulation produced an invalid or empty mesh: {reason}")]
    Triangulation { reason: String },
    #[error("bone auto-weighting requires at least one bone segment")]
    EmptyBoneList,
    #[error("max_influences must be in 1..={MAX_BONE_INFLUENCES_PER_VERTEX_2D}, got {value}")]
    InvalidMaxInfluences { value: usize },
    #[error("bone segment {index} contains non-finite coordinates or negative radius")]
    InvalidBoneSegment { index: usize },
    #[error("vertex {index} contains non-finite coordinates")]
    NonFiniteVertex { index: usize },
    #[error("skin weight normalization failed: {reason}")]
    WeightNormalization { reason: String },
    #[error("bone {bone} has a singular or out-of-range world affine")]
    InvalidBoneAffine { bone: u16 },
}

/// Extracts tight alpha contours from `rgba`, simplifies them, optionally adds
/// interior Steiner points, triangulates with constrained Delaunay edge flips,
/// and returns normalized UVs and Y-up local vertices.
pub fn bake_sprite_mesh(
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &SpriteMeshBakeOptions,
) -> Result<BakedSpriteMesh2D, MeshBakeError> {
    validate_bake_inputs(rgba, width, height, options)?;
    let max_verts = options
        .max_vertices
        .min(MAX_ATTACHMENT_VERTICES_2D)
        .min(usize::from(u16::MAX));

    let loops = extract_marching_squares_contours(rgba, width, height, options.alpha_threshold)?;
    if loops.is_empty() {
        return Err(MeshBakeError::EmptySilhouette {
            threshold: options.alpha_threshold,
        });
    }

    let mut outer_loops: Vec<ContourLoop> = Vec::new();
    for raw_loop in loops {
        // Marching-squares emits positive signed area for exterior opaque
        // boundaries and negative signed area for interior alpha-0 holes.
        if signed_area(&raw_loop) < 0.25 {
            continue;
        }
        let mut simplified = simplify_closed_rdp(&raw_loop, options.simplify_tolerance);
        if simplified.len() < 3 {
            continue;
        }
        if signed_area(&simplified) < 0.0 {
            simplified.reverse();
        }
        if options.outline_padding > 0.0 {
            simplified = expand_contour_outward(&simplified, options.outline_padding, width as f32, height as f32);
        }
        let area = signed_area(&simplified).abs();
        if area >= 0.25 {
            outer_loops.push(ContourLoop::new(simplified, area));
        }
    }

    if outer_loops.is_empty() {
        let fallback = fallback_opaque_bbox_loop(rgba, width, height, options.alpha_threshold, options.outline_padding)
            .ok_or(MeshBakeError::EmptySilhouette {
                threshold: options.alpha_threshold,
            })?;
        let area = signed_area(&fallback).abs();
        outer_loops.push(ContourLoop::new(fallback, area));
    }

    let top_level = filter_outer_islands(outer_loops, width as f32, height as f32);
    let total_hull_vertices: usize = top_level.iter().map(Vec::len).sum();
    if total_hull_vertices > max_verts {
        return Err(MeshBakeError::TooManyVertices {
            count: total_hull_vertices,
            limit: max_verts,
        });
    }

    type TriangulatedIsland = (Vec<Vec2>, Vec<Vec2>, Vec<[usize; 3]>);

    let mut all_hull_pixels: Vec<Vec2> = Vec::with_capacity(total_hull_vertices);
    let mut all_interior_pixels: Vec<Vec2> = Vec::new();
    let mut island_meshes: Vec<TriangulatedIsland> = Vec::with_capacity(top_level.len());

    let mut remaining_budget = max_verts - total_hull_vertices;
    for contour in top_level {
        let interior = if options.interior_grid_spacing > 0.0 && remaining_budget > 0 {
            let pts = sample_interior_steiner_points(&contour, options.interior_grid_spacing, remaining_budget);
            remaining_budget = remaining_budget.saturating_sub(pts.len());
            pts
        } else {
            Vec::new()
        };
        let (kept_interior, tris) = triangulate_island_cdt(&contour, &interior)?;
        island_meshes.push((contour, kept_interior, tris));
    }

    let mut hull_offsets = Vec::with_capacity(island_meshes.len());
    for (contour, _, _) in &island_meshes {
        hull_offsets.push(all_hull_pixels.len());
        all_hull_pixels.extend_from_slice(contour);
    }
    let hull_count = all_hull_pixels.len();

    let mut interior_offsets = Vec::with_capacity(island_meshes.len());
    for (_, interior, _) in &island_meshes {
        interior_offsets.push(hull_count + all_interior_pixels.len());
        all_interior_pixels.extend_from_slice(interior);
    }

    let total_vertices = hull_count + all_interior_pixels.len();
    if total_vertices > max_verts {
        return Err(MeshBakeError::TooManyVertices {
            count: total_vertices,
            limit: max_verts,
        });
    }

    let mut indices: Vec<u16> = Vec::new();
    for (island_idx, (contour, _, tris)) in island_meshes.iter().enumerate() {
        let local_hull_len = contour.len();
        let h_off = hull_offsets[island_idx];
        let i_off = interior_offsets[island_idx];
        let remap = |v: usize| -> u16 {
            if v < local_hull_len {
                (h_off + v) as u16
            } else {
                (i_off + (v - local_hull_len)) as u16
            }
        };
        for &[a, b, c] in tris {
            // Flip winding from pixel-space (Y-down) CCW to engine-space (Y-up) CCW.
            indices.push(remap(a));
            indices.push(remap(c));
            indices.push(remap(b));
        }
    }

    if indices.is_empty() || indices.len() > MAX_ATTACHMENT_INDICES_2D {
        return Err(MeshBakeError::Triangulation {
            reason: format!("triangle index count {} out of valid range", indices.len()),
        });
    }

    let w_f = width as f32;
    let h_f = height as f32;
    let inv_ppu = 1.0 / options.pixels_per_unit;
    let pivot_px_x = options.pivot.x * w_f;
    let pivot_px_y = (1.0 - options.pivot.y) * h_f;

    let mut vertices = Vec::with_capacity(total_vertices);
    let mut uvs = Vec::with_capacity(total_vertices);
    for p in all_hull_pixels.into_iter().chain(all_interior_pixels) {
        let px = p.x.clamp(0.0, w_f);
        let py = p.y.clamp(0.0, h_f);
        uvs.push(Vec2::new(px / w_f, py / h_f));
        vertices.push(Vec2::new((px - pivot_px_x) * inv_ppu, (pivot_px_y - py) * inv_ppu));
    }

    Ok(BakedSpriteMesh2D {
        vertices,
        uvs,
        indices,
        hull_vertex_count: hull_count as u16,
    })
}

/// Computes normalized per-vertex bone weights using smooth inverse-distance
/// segment falloff, keeping up to `max_influences` strongest bones per vertex.
pub fn compute_auto_bone_weights(
    vertices: &[Vec2],
    bones: &[BoneSegment2D],
    max_influences: usize,
) -> Result<SkinInfluences, MeshBakeError> {
    if bones.is_empty() {
        return Err(MeshBakeError::EmptyBoneList);
    }
    if max_influences == 0 || max_influences > MAX_BONE_INFLUENCES_PER_VERTEX_2D {
        return Err(MeshBakeError::InvalidMaxInfluences { value: max_influences });
    }
    for (idx, bone) in bones.iter().enumerate() {
        if !bone.start.is_finite() || !bone.end.is_finite() || !bone.radius.is_finite() || bone.radius < 0.0 {
            return Err(MeshBakeError::InvalidBoneSegment { index: idx });
        }
    }
    for (idx, v) in vertices.iter().enumerate() {
        if !v.is_finite() {
            return Err(MeshBakeError::NonFiniteVertex { index: idx });
        }
    }

    let cap = max_influences.min(bones.len());
    let mut counts = Vec::with_capacity(vertices.len());
    let mut influences = Vec::with_capacity(vertices.len() * cap);
    let mut scored: Vec<(u16, f32)> = Vec::with_capacity(bones.len());

    for &vertex in vertices {
        scored.clear();
        for bone in bones {
            let dist = point_to_segment_distance(vertex, bone.start, bone.end);
            let seg_len = (bone.end - bone.start).length();
            let sigma = if bone.radius > 0.0 {
                bone.radius
            } else {
                seg_len.max(1.0) * 0.5
            };
            let normalized_dist = dist / sigma;
            let raw_weight = 1.0 / (normalized_dist * normalized_dist + 1e-4);
            scored.push((bone.bone_index, raw_weight));
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        scored.truncate(cap);

        counts.push(scored.len() as u8);
        for &(joint, weight) in &scored {
            influences.push(SkinInfluence::new(joint, weight));
        }
    }

    SkinInfluences::new(counts, influences).map_err(|err| MeshBakeError::WeightNormalization {
        reason: err.to_string(),
    })
}

/// Computes bone-local bind positions paired 1-to-1 with `influences` from
/// skeleton-space `vertices` and each bone's setup world affine.
pub fn compute_bind_positions(
    vertices: &[Vec2],
    influences: &SkinInfluences,
    bone_world_affines: &[Affine2],
) -> Result<Vec<Vec2>, MeshBakeError> {
    let mut inv_affines = Vec::with_capacity(bone_world_affines.len());
    for (idx, affine) in bone_world_affines.iter().enumerate() {
        if affine.matrix2.determinant().abs() <= 1e-8 {
            return Err(MeshBakeError::InvalidBoneAffine { bone: idx as u16 });
        }
        inv_affines.push(affine.inverse());
    }

    let mut bind_positions = Vec::new();
    for (v_idx, &vertex) in vertices.iter().enumerate() {
        let Some(slice) = influences.vertex(v_idx) else {
            break;
        };
        for inf in slice {
            let Some(inv) = inv_affines.get(usize::from(inf.joint)) else {
                return Err(MeshBakeError::InvalidBoneAffine { bone: inf.joint });
            };
            bind_positions.push(inv.transform_point2(vertex));
        }
    }
    Ok(bind_positions)
}

fn validate_bake_inputs(
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &SpriteMeshBakeOptions,
) -> Result<(), MeshBakeError> {
    if width == 0 || height == 0 {
        return Err(MeshBakeError::ZeroDimensions { width, height });
    }
    if width > MAX_MESH_BAKE_DIMENSION || height > MAX_MESH_BAKE_DIMENSION {
        return Err(MeshBakeError::ImageTooLarge {
            width,
            height,
            max_dimension: MAX_MESH_BAKE_DIMENSION,
        });
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(MeshBakeError::InvalidOption {
            field: "dimensions",
            reason: "RGBA byte count overflows usize",
        })?;
    if rgba.len() != expected {
        return Err(MeshBakeError::BufferLengthMismatch {
            actual: rgba.len(),
            width,
            height,
            expected,
        });
    }
    if options.alpha_threshold == 0 {
        return Err(MeshBakeError::InvalidOption {
            field: "alpha_threshold",
            reason: "must be >= 1",
        });
    }
    if !options.simplify_tolerance.is_finite() || options.simplify_tolerance < 0.0 {
        return Err(MeshBakeError::InvalidOption {
            field: "simplify_tolerance",
            reason: "must be finite and >= 0",
        });
    }
    if !options.outline_padding.is_finite() || options.outline_padding < 0.0 {
        return Err(MeshBakeError::InvalidOption {
            field: "outline_padding",
            reason: "must be finite and >= 0",
        });
    }
    if !options.interior_grid_spacing.is_finite()
        || options.interior_grid_spacing < 0.0
        || (options.interior_grid_spacing > 0.0 && options.interior_grid_spacing < MIN_INTERIOR_GRID_SPACING)
    {
        return Err(MeshBakeError::InvalidOption {
            field: "interior_grid_spacing",
            reason: "must be finite and either 0 or >= 0.5",
        });
    }
    if !options.pixels_per_unit.is_finite() || options.pixels_per_unit <= 0.0 {
        return Err(MeshBakeError::InvalidOption {
            field: "pixels_per_unit",
            reason: "must be finite and > 0",
        });
    }
    if !options.pivot.is_finite() {
        return Err(MeshBakeError::InvalidOption {
            field: "pivot",
            reason: "must be finite",
        });
    }
    if options.max_vertices < 3 {
        return Err(MeshBakeError::InvalidOption {
            field: "max_vertices",
            reason: "must be >= 3",
        });
    }
    Ok(())
}

#[inline]
fn pack_grid_point(x: i32, y: i32) -> u32 {
    ((y as u32) << 16) | ((x as u32) & 0xFFFF)
}

#[inline]
fn unpack_grid_point(packed: u32) -> Vec2 {
    let x = (packed & 0xFFFF) as u16 as f32 * 0.5;
    let y = (packed >> 16) as u16 as f32 * 0.5;
    Vec2::new(x, y)
}

fn extract_marching_squares_contours(
    rgba: &[u8],
    width: u32,
    height: u32,
    threshold: u8,
) -> Result<Vec<Vec<Vec2>>, MeshBakeError> {
    let w = width as usize;
    let h = height as usize;

    // Flat directed edge list `(from_packed, to_packed)` avoids per-vertex heap
    // allocations and eliminates quadratic scanning of drained map entries.
    let mut edges: Vec<(u32, u32)> = Vec::new();
    let mut push_seg = |a: (i32, i32), b: (i32, i32)| -> Result<(), MeshBakeError> {
        if edges.len() >= MAX_CONTOUR_POINTS_2D {
            return Err(MeshBakeError::TooManyContourPoints {
                count: edges.len() + 1,
                limit: MAX_CONTOUR_POINTS_2D,
            });
        }
        edges.push((pack_grid_point(a.0, a.1), pack_grid_point(b.0, b.1)));
        Ok(())
    };

    let is_solid = |x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || (x as usize) >= w || (y as usize) >= h {
            return false;
        }
        rgba[((y as usize) * w + (x as usize)) * 4 + 3] >= threshold
    };

    let h_i32 = height as i32;
    let w_i32 = width as i32;
    for cy in -1..h_i32 {
        let row_solid = |x: i32, y: i32| is_solid(x, y);
        let mut tl = false;
        let mut bl = false;
        for cx in -1..w_i32 {
            let tr = row_solid(cx + 1, cy);
            let br = row_solid(cx + 1, cy + 1);
            let mask = (u8::from(tl) << 3) | (u8::from(tr) << 2) | (u8::from(br) << 1) | (u8::from(bl));
            tl = tr;
            bl = br;
            if mask == 0 || mask == 15 {
                continue;
            }
            let x2 = (cx + 1) * 2;
            let y2 = (cy + 1) * 2;
            let top = (x2, y2 - 1);
            let right = (x2 + 1, y2);
            let bottom = (x2, y2 + 1);
            let left = (x2 - 1, y2);
            match mask {
                1 => push_seg(left, bottom)?,
                2 => push_seg(bottom, right)?,
                3 => push_seg(left, right)?,
                4 => push_seg(right, top)?,
                5 => {
                    push_seg(left, top)?;
                    push_seg(right, bottom)?;
                }
                6 => push_seg(bottom, top)?,
                7 => push_seg(left, top)?,
                8 => push_seg(top, left)?,
                9 => push_seg(top, bottom)?,
                10 => {
                    push_seg(top, right)?;
                    push_seg(bottom, left)?;
                }
                11 => push_seg(top, right)?,
                12 => push_seg(right, left)?,
                13 => push_seg(right, bottom)?,
                14 => push_seg(bottom, left)?,
                _ => {}
            }
        }
    }

    if edges.is_empty() {
        return Ok(Vec::new());
    }
    edges.sort_unstable();

    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for start_idx in 0..edges.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let start = edges[start_idx].0;
        let mut cur = edges[start_idx].1;
        let mut loop_pts = vec![unpack_grid_point(start)];
        while cur != start {
            loop_pts.push(unpack_grid_point(cur));
            let base = edges.partition_point(|&(from, _)| from < cur);
            let mut next_edge_idx = None;
            let mut scan = base;
            while scan < edges.len() && edges[scan].0 == cur {
                if !used[scan] {
                    next_edge_idx = Some(scan);
                }
                scan += 1;
            }
            let Some(chosen) = next_edge_idx else {
                break;
            };
            used[chosen] = true;
            cur = edges[chosen].1;
        }
        if loop_pts.len() >= 3 {
            loops.push(loop_pts);
        }
    }
    Ok(loops)
}

fn signed_area(poly: &[Vec2]) -> f32 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut acc = 0.0_f64;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        acc += f64::from(a.x) * f64::from(b.y) - f64::from(b.x) * f64::from(a.y);
    }
    (acc * 0.5) as f32
}

fn collapse_collinear_closed(points: &[Vec2]) -> Vec<Vec2> {
    let dedup = remove_collinear_duplicates(points);
    let n = dedup.len();
    if n <= 3 {
        return dedup;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = dedup[(i + n - 1) % n];
        let curr = dedup[i];
        let next = dedup[(i + 1) % n];
        let d1 = curr - prev;
        let d2 = next - curr;
        if d1.perp_dot(d2).abs() > 1e-5 || d1.dot(d2) <= 0.0 {
            out.push(curr);
        }
    }
    if out.len() >= 3 { out } else { dedup }
}

fn simplify_closed_rdp(points: &[Vec2], tolerance: f32) -> Vec<Vec2> {
    let reduced = collapse_collinear_closed(points);
    if reduced.len() <= 3 || tolerance <= 0.0 {
        return reduced;
    }
    let mut min_idx = 0usize;
    let mut max_idx = 0usize;
    let mut min_key = (reduced[0].x, reduced[0].y);
    let mut max_key = min_key;
    for (i, &p) in reduced.iter().enumerate().skip(1) {
        let key = (p.x, p.y);
        if key < min_key {
            min_key = key;
            min_idx = i;
        }
        if key > max_key {
            max_key = key;
            max_idx = i;
        }
    }
    if min_idx == max_idx {
        return reduced;
    }
    let (i0, i1) = if min_idx < max_idx {
        (min_idx, max_idx)
    } else {
        (max_idx, min_idx)
    };
    let half1: Vec<Vec2> = reduced[i0..=i1].to_vec();
    let mut half2: Vec<Vec2> = Vec::with_capacity(reduced.len() - (i1 - i0) + 1);
    half2.extend_from_slice(&reduced[i1..]);
    half2.extend_from_slice(&reduced[..=i0]);

    let s1 = rdp_open_iterative(&half1, tolerance);
    let s2 = rdp_open_iterative(&half2, tolerance);

    let mut combined = Vec::with_capacity(s1.len() + s2.len());
    combined.extend_from_slice(&s1[..s1.len().saturating_sub(1)]);
    combined.extend_from_slice(&s2[..s2.len().saturating_sub(1)]);
    remove_collinear_duplicates(&combined)
}

fn rdp_open_iterative(points: &[Vec2], tolerance: f32) -> Vec<Vec2> {
    let n = points.len();
    if n <= 2 {
        return points.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((first, last)) = stack.pop() {
        if last <= first + 1 {
            continue;
        }
        let start = points[first];
        let end = points[last];
        let mut max_dist = 0.0_f32;
        let mut max_idx = first;
        for (i, &p) in points.iter().enumerate().take(last).skip(first + 1) {
            let dist = point_to_segment_distance(p, start, end);
            if dist > max_dist {
                max_dist = dist;
                max_idx = i;
            }
        }
        if max_dist > tolerance {
            keep[max_idx] = true;
            stack.push((first, max_idx));
            stack.push((max_idx, last));
        }
    }
    points
        .iter()
        .enumerate()
        .filter_map(|(idx, &p)| keep[idx].then_some(p))
        .collect()
}

fn remove_collinear_duplicates(points: &[Vec2]) -> Vec<Vec2> {
    let mut cleaned: Vec<Vec2> = Vec::with_capacity(points.len());
    for &p in points {
        if cleaned.last().is_none_or(|last| last.distance_squared(p) > 1e-6) {
            cleaned.push(p);
        }
    }
    while cleaned.len() > 2 && cleaned[0].distance_squared(*cleaned.last().expect("non-empty")) <= 1e-6 {
        cleaned.pop();
    }
    cleaned
}

fn expand_contour_outward(poly: &[Vec2], padding: f32, width: f32, height: f32) -> Vec<Vec2> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = poly[(i + n - 1) % n];
        let curr = poly[i];
        let next = poly[(i + 1) % n];
        let e1 = (curr - prev).normalize_or_zero();
        let e2 = (next - curr).normalize_or_zero();
        let n1 = Vec2::new(e1.y, -e1.x);
        let n2 = Vec2::new(e2.y, -e2.x);
        let miter = n1 + n2;
        let offset = if miter.length_squared() > 1e-4 {
            let dir = miter.normalize();
            let scale = (1.0 / dir.dot(n1).max(0.5)).min(2.0);
            dir * (padding * scale)
        } else {
            n1 * padding
        };
        let shifted = curr + offset;
        out.push(Vec2::new(shifted.x.clamp(0.0, width), shifted.y.clamp(0.0, height)));
    }
    out
}

fn fallback_opaque_bbox_loop(rgba: &[u8], width: u32, height: u32, threshold: u8, padding: f32) -> Option<Vec<Vec2>> {
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            let alpha = rgba[((y as usize) * (width as usize) + (x as usize)) * 4 + 3];
            if alpha >= threshold {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
            }
        }
    }
    if !found {
        return None;
    }
    let x0 = (min_x as f32 - padding).max(0.0);
    let y0 = (min_y as f32 - padding).max(0.0);
    let x1 = (max_x as f32 + padding).min(width as f32);
    let y1 = (max_y as f32 + padding).min(height as f32);
    Some(vec![
        Vec2::new(x0, y0),
        Vec2::new(x1, y0),
        Vec2::new(x1, y1),
        Vec2::new(x0, y1),
    ])
}

struct ContourLoop {
    points: Vec<Vec2>,
    abs_area: f32,
    min: Vec2,
    max: Vec2,
}

impl ContourLoop {
    fn new(points: Vec<Vec2>, abs_area: f32) -> Self {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for &p in &points {
            min = min.min(p);
            max = max.max(p);
        }
        Self {
            points,
            abs_area,
            min,
            max,
        }
    }
}

/// Drops contours nested inside a strictly larger outer contour using a 32x32
/// uniform spatial grid over kept outer islands.
fn filter_outer_islands(mut loops: Vec<ContourLoop>, width: f32, height: f32) -> Vec<Vec<Vec2>> {
    const GRID_DIM: usize = 32;
    if loops.len() <= 1 {
        return loops.into_iter().map(|l| l.points).collect();
    }
    loops.sort_by(|a, b| b.abs_area.total_cmp(&a.abs_area));

    let inv_cell_x = (GRID_DIM as f32) / width.max(1.0);
    let inv_cell_y = (GRID_DIM as f32) / height.max(1.0);
    let cell_of = |x: f32, y: f32| -> (usize, usize) {
        let cx = ((x * inv_cell_x).floor() as isize).clamp(0, GRID_DIM as isize - 1) as usize;
        let cy = ((y * inv_cell_y).floor() as isize).clamp(0, GRID_DIM as isize - 1) as usize;
        (cx, cy)
    };

    let mut grid: Vec<Vec<usize>> = vec![Vec::new(); GRID_DIM * GRID_DIM];
    let mut kept: Vec<ContourLoop> = Vec::new();

    for candidate in loops {
        let probe = candidate.points[0];
        let (gx, gy) = cell_of(probe.x, probe.y);
        let nested = grid[gy * GRID_DIM + gx].iter().any(|&idx| {
            let other = &kept[idx];
            other.abs_area > candidate.abs_area
                && probe.x >= other.min.x
                && probe.x <= other.max.x
                && probe.y >= other.min.y
                && probe.y <= other.max.y
                && point_in_polygon(probe, &other.points)
        });
        if !nested {
            let idx = kept.len();
            let (x0, y0) = cell_of(candidate.min.x, candidate.min.y);
            let (x1, y1) = cell_of(candidate.max.x, candidate.max.y);
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    grid[cy * GRID_DIM + cx].push(idx);
                }
            }
            kept.push(candidate);
        }
    }

    kept.into_iter().map(|l| l.points).collect()
}

fn point_in_polygon(point: Vec2, poly: &[Vec2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let crosses = (a.y > point.y) != (b.y > point.y);
        if crosses {
            let x_intersect = a.x + (point.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if point.x < x_intersect {
                inside = !inside;
            }
        }
    }
    inside
}

fn sample_interior_steiner_points(contour: &[Vec2], spacing: f32, max_points: usize) -> Vec<Vec2> {
    let mut min_p = Vec2::splat(f32::INFINITY);
    let mut max_p = Vec2::splat(f32::NEG_INFINITY);
    for &p in contour {
        min_p = min_p.min(p);
        max_p = max_p.max(p);
    }
    let span_x = (max_p.x - min_p.x).max(0.0);
    let span_y = (max_p.y - min_p.y).max(0.0);
    let cols = ((span_x / spacing).ceil() as usize).min(MAX_ATTACHMENT_VERTICES_2D);
    let rows = ((span_y / spacing).ceil() as usize).min(MAX_ATTACHMENT_VERTICES_2D);
    let margin = spacing * 0.35;
    let mut out = Vec::new();
    for row in 0..rows {
        if out.len() >= max_points {
            break;
        }
        let y = min_p.y + (row as f32 + 0.5) * spacing;
        if y >= max_p.y {
            break;
        }
        for col in 0..cols {
            if out.len() >= max_points {
                break;
            }
            let x = min_p.x + (col as f32 + 0.5) * spacing;
            if x >= max_p.x {
                break;
            }
            let pt = Vec2::new(x, y);
            if point_in_polygon(pt, contour) && min_edge_distance(pt, contour) >= margin {
                out.push(pt);
            }
        }
    }
    out
}

fn min_edge_distance(point: Vec2, poly: &[Vec2]) -> f32 {
    let mut best = f32::INFINITY;
    let n = poly.len();
    for i in 0..n {
        let d = point_to_segment_distance(point, poly[i], poly[(i + 1) % n]);
        best = best.min(d);
    }
    best
}

fn point_to_segment_distance(point: Vec2, start: Vec2, end: Vec2) -> f32 {
    let ab = end - start;
    let len_sq = ab.length_squared();
    if len_sq <= 1e-12 {
        return point.distance(start);
    }
    let t = ((point - start).dot(ab) / len_sq).clamp(0.0, 1.0);
    let proj = start + ab * t;
    point.distance(proj)
}

#[cfg(test)]
#[path = "tests/mesh_baker/mod.rs"]
mod tests;
