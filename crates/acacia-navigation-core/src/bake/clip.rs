//! Polygon-vs-polygon clipping in the XZ plane for runtime obstacle
//! carving.
//!
//! Given a convex base polygon `P` and a convex obstacle footprint `O`
//! (both CCW), the runtime carver needs to retain the part of `P` that
//! lies OUTSIDE `O`. The result of `P - O` is a (possibly non-convex,
//! possibly multi-piece) region. We partition it into a set of CONVEX
//! sub-polygons via the following construction:
//!
//! For each edge `E_i` of `O` (in CCW order):
//!   1. Take a fresh copy of `P`.
//!   2. Clip it to the OUTSIDE half-plane of `E_i`. The result is a
//!      convex sub-polygon `R_i` whose interior lies on the far side of
//!      `E_i` from the obstacle.
//!   3. For every earlier obstacle edge `E_j` with `j < i`, clip `R_i`
//!      against the INSIDE half-plane of `E_j`. This ensures `R_i` only
//!      contains points outside `E_i` but inside every earlier edge --
//!      i.e. the "first exit" partition: a point is assigned to the
//!      slab corresponding to the lowest-index edge through which it
//!      exits the obstacle.
//!
//! The resulting `R_0, ..., R_{N-1}` are pairwise disjoint and tile
//! `P - O`. Each is convex (intersection of convex regions). When `O`
//! is entirely outside `P`, slab 0 equals `P` and every other slab is
//! empty. When `O` is entirely inside `P`, the slabs form a "windmill"
//! of convex pieces around the obstacle. When `P` is entirely inside
//! `O` (or coincident with it), every slab is empty.
//!
//! Multi-obstacle case: we apply the construction sequentially. After
//! subtracting `O_1`, each surviving piece is fed through the same
//! algorithm with `O_2`, and so on. Sub-pieces stay convex throughout,
//! so the algorithm degrades gracefully as obstacle count grows.

use glam::Vec2;

/// Distance below which two clipped vertices are considered the same
/// point and de-duplicated. Slightly larger than the SAT epsilon used
/// elsewhere because clip math accumulates floating-point error.
const DEDUP_EPS: f32 = 1e-3;

/// Squared length below which a clipped polygon edge is treated as
/// degenerate and dropped.
const DEDUP_EPS_SQ: f32 = DEDUP_EPS * DEDUP_EPS;

/// Half-plane side relative to a directed edge `(a, b)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// `keep` = points on the LEFT (or on the edge itself).
    Left,
    /// `keep` = points on the RIGHT (or on the edge itself).
    Right,
}

/// Clip a convex polygon against the half-plane defined by directed
/// edge `(a, b)`. Returns the part of `polygon` on the `side` of the
/// edge. Sutherland-Hodgman, single-pass. The polygon must be CCW; the
/// result is CCW (or empty).
fn clip_polygon_half_plane(polygon: &[Vec2], a: Vec2, b: Vec2, side: Side) -> Vec<Vec2> {
    if polygon.len() < 3 {
        return Vec::new();
    }
    let edge = b - a;
    let mut out: Vec<Vec2> = Vec::with_capacity(polygon.len() + 2);
    let n = polygon.len();
    for i in 0..n {
        let curr = polygon[i];
        let next = polygon[(i + 1) % n];
        let curr_signed = edge.x * (curr.y - a.y) - edge.y * (curr.x - a.x);
        let next_signed = edge.x * (next.y - a.y) - edge.y * (next.x - a.x);
        let curr_in = match side {
            Side::Left => curr_signed >= -1e-6,
            Side::Right => curr_signed <= 1e-6,
        };
        let next_in = match side {
            Side::Left => next_signed >= -1e-6,
            Side::Right => next_signed <= 1e-6,
        };
        if curr_in {
            push_dedup(&mut out, curr);
        }
        if curr_in != next_in {
            // Compute the intersection of segment (curr -> next) with
            // the line through (a, b). Use the signed-area parameters
            // we already have: t = curr_signed / (curr_signed -
            // next_signed). Falls back gracefully when the segment is
            // parallel to the clip line (denominator near zero) by
            // pushing the boundary-touch vertex.
            let denom = curr_signed - next_signed;
            if denom.abs() < 1e-9 {
                push_dedup(&mut out, next);
            } else {
                let t = curr_signed / denom;
                let ix = curr.x + t * (next.x - curr.x);
                let iz = curr.y + t * (next.y - curr.y);
                push_dedup(&mut out, Vec2::new(ix, iz));
            }
        }
    }
    // Final dedupe: if the last vertex equals the first, drop it.
    if out.len() >= 2 {
        let first = out[0];
        let last = *out.last().unwrap();
        if (first - last).length_squared() < DEDUP_EPS_SQ {
            out.pop();
        }
    }
    if out.len() < 3 {
        Vec::new()
    } else {
        out
    }
}

/// Push a vertex to `out`, skipping if it equals the previous vertex
/// (within `DEDUP_EPS`). Keeps clipped polygons free of zero-length
/// edges.
fn push_dedup(out: &mut Vec<Vec2>, v: Vec2) {
    if let Some(&last) = out.last() {
        if (last - v).length_squared() < DEDUP_EPS_SQ {
            return;
        }
    }
    out.push(v);
}

/// Subtract a convex obstacle from a convex polygon, returning a set
/// of convex sub-polygons whose union is `polygon - obstacle`.
///
/// Both inputs must be CCW with at least 3 vertices. Degenerate inputs
/// (fewer than 3 vertices) yield an empty result for the polygon and
/// the polygon unchanged for the obstacle.
///
/// The algorithm partitions the difference region into `N` convex
/// "slabs", one per obstacle edge: slab `i` contains points outside
/// edge `E_i` but inside every earlier obstacle edge (first-exit
/// partition). Slabs that come out empty (because the polygon does
/// not extend past that edge) are dropped. The algorithm handles all
/// overlap cases robustly:
///
/// * polygon and obstacle disjoint: a single slab equal to the
///   original polygon (one slab swallows the whole polygon, the rest
///   are empty);
/// * polygon entirely inside (or coincident with) obstacle: every
///   slab is empty -- the polygon is dropped;
/// * obstacle entirely inside polygon: slabs form a "windmill" of
///   convex pieces around the obstacle;
/// * partial overlap: a mix of full / partial / empty slabs that
///   together tile the polygon-minus-obstacle region.
pub(crate) fn subtract_obstacle_from_polygon(
    polygon: &[Vec2],
    obstacle: &[Vec2],
) -> Vec<Vec<Vec2>> {
    if polygon.len() < 3 {
        return Vec::new();
    }
    if obstacle.len() < 3 {
        return vec![polygon.to_vec()];
    }
    let n = obstacle.len();
    let mut pieces: Vec<Vec<Vec2>> = Vec::with_capacity(n);
    for i in 0..n {
        let a = obstacle[i];
        let b = obstacle[(i + 1) % n];
        // Step 1: clip polygon to OUTSIDE of edge E_i. For a CCW
        // obstacle, the outside is on the RIGHT of the directed edge
        // (a -> b).
        let mut piece = clip_polygon_half_plane(polygon, a, b, Side::Right);
        if piece.len() < 3 {
            continue;
        }
        // Step 2: "first exit" partitioning. Clip against the INSIDE
        // of every EARLIER obstacle edge so a point outside multiple
        // obstacle edges lands in the smallest-index slab only. CCW
        // inside is on the LEFT.
        for j in 0..i {
            let aa = obstacle[j];
            let bb = obstacle[(j + 1) % n];
            piece = clip_polygon_half_plane(&piece, aa, bb, Side::Left);
            if piece.len() < 3 {
                break;
            }
        }
        if piece.len() >= 3 {
            pieces.push(piece);
        }
    }
    pieces
}

/// Sequentially subtract every obstacle in `obstacles` from `polygon`,
/// returning a set of convex sub-polygons whose union is the polygon
/// minus the union of the obstacles. Suitable when a single base
/// polygon overlaps multiple obstacle footprints.
pub(crate) fn subtract_obstacles_from_polygon(
    polygon: &[Vec2],
    obstacles: &[&[Vec2]],
) -> Vec<Vec<Vec2>> {
    if obstacles.is_empty() {
        return vec![polygon.to_vec()];
    }
    let mut current: Vec<Vec<Vec2>> = vec![polygon.to_vec()];
    for obstacle in obstacles {
        let mut next: Vec<Vec<Vec2>> = Vec::with_capacity(current.len() * 2);
        for piece in &current {
            let sub = subtract_obstacle_from_polygon(piece, obstacle);
            next.extend(sub);
        }
        current = next;
        if current.is_empty() {
            return Vec::new();
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ccw_square(cx: f32, cz: f32, half: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(cx - half, cz - half),
            Vec2::new(cx + half, cz - half),
            Vec2::new(cx + half, cz + half),
            Vec2::new(cx - half, cz + half),
        ]
    }

    #[test]
    fn subtract_disjoint_keeps_polygon() {
        let poly = ccw_square(0.0, 0.0, 1.0);
        let obstacle = ccw_square(5.0, 5.0, 1.0);
        let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
        // For disjoint shapes, the slab algorithm produces a single
        // piece equal to the input polygon (one obstacle edge wraps
        // the polygon, others contribute empty slabs).
        assert_eq!(pieces.len(), 1, "expected one piece, got {:?}", pieces);
        // Compare areas as a robust equality check (vertex order may
        // start at a different index after the clip walk).
        let in_area = polygon_area_ccw(&poly).abs();
        let out_area = polygon_area_ccw(&pieces[0]).abs();
        assert!(
            (in_area - out_area).abs() < 1e-3,
            "disjoint subtract should preserve area, got {} vs {}",
            out_area,
            in_area
        );
    }

    #[test]
    fn subtract_contained_returns_empty() {
        let poly = ccw_square(0.0, 0.0, 1.0);
        let obstacle = ccw_square(0.0, 0.0, 5.0);
        let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
        assert!(pieces.is_empty());
    }

    #[test]
    fn subtract_identical_polygon_returns_empty() {
        // Polygon coincident with obstacle: every slab is empty
        // because the polygon vertices lie exactly on the obstacle
        // edges. Verifies the degenerate case that the SAT-overlap
        // pre-filter would otherwise pass through.
        let poly = ccw_square(0.0, 0.0, 1.0);
        let obstacle = ccw_square(0.0, 0.0, 1.0);
        let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
        assert!(pieces.is_empty(), "coincident shapes should yield no piece");
    }

    #[test]
    fn subtract_centered_obstacle_produces_ring_of_four() {
        // Polygon: 10x10 square. Obstacle: 2x2 centered. Expect 4
        // convex slabs forming a ring around the obstacle.
        let poly = ccw_square(0.0, 0.0, 5.0);
        let obstacle = ccw_square(0.0, 0.0, 1.0);
        let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
        assert_eq!(
            pieces.len(),
            4,
            "expected 4 ring slabs, got {}: {:?}",
            pieces.len(),
            pieces
        );
        // None of the pieces should contain the obstacle center.
        for piece in &pieces {
            assert!(
                !point_inside_ccw_polygon(Vec2::new(0.0, 0.0), piece),
                "ring slab should not contain obstacle center: {:?}",
                piece
            );
        }
    }

    /// Local helper: strict point-in-CCW-convex-polygon test used by
    /// the test module to verify slab containment / exclusion.
    fn point_inside_ccw_polygon(p: Vec2, poly: &[Vec2]) -> bool {
        let n = poly.len();
        if n < 3 {
            return false;
        }
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            if cross <= 1e-5 {
                return false;
            }
        }
        true
    }

    #[test]
    fn subtract_corner_obstacle_produces_l_shape() {
        // Polygon: 10x10 (-5..5). Obstacle: 4x4 at corner (3..5, 3..5).
        let poly = ccw_square(0.0, 0.0, 5.0);
        let obstacle = vec![
            Vec2::new(3.0, 3.0),
            Vec2::new(5.0, 3.0),
            Vec2::new(5.0, 5.0),
            Vec2::new(3.0, 5.0),
        ];
        let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
        // 4 candidate slabs; the slab "outside the (3,3)->(5,3) edge"
        // (i.e. below z=3) and the slab "outside the (5,3)->(5,5) edge"
        // (i.e. left of x=5 ... wait, that's actually the wrong side for
        // a CCW obstacle). For the (5,5)->(3,5) edge (top), outside is
        // above z=5 -> outside polygon -> empty. For the (3,5)->(3,3)
        // edge (left), outside is left of x=3 -> non-empty. Expect
        // exactly 2 non-empty slabs.
        assert!(
            !pieces.is_empty(),
            "L-shape carve must produce at least one slab"
        );
        let area: f32 = pieces.iter().map(|p| polygon_area_ccw(p).abs()).sum();
        let expected = 10.0 * 10.0 - 2.0 * 2.0;
        assert!(
            (area - expected).abs() < 1e-3,
            "L-shape total area {} expected {}",
            area,
            expected
        );
    }

    #[test]
    fn subtract_multiple_obstacles_compose() {
        let poly = ccw_square(0.0, 0.0, 5.0);
        let o1 = ccw_square(-3.0, -3.0, 1.0);
        let o2 = ccw_square(3.0, 3.0, 1.0);
        let pieces = subtract_obstacles_from_polygon(&poly, &[&o1, &o2]);
        let total_area: f32 = pieces.iter().map(|p| polygon_area_ccw(p).abs()).sum();
        let expected = 10.0 * 10.0 - 2.0 * 2.0 - 2.0 * 2.0;
        assert!(
            (total_area - expected).abs() < 1e-3,
            "two-obstacle subtraction area {} expected {}",
            total_area,
            expected
        );
    }

    fn polygon_area_ccw(poly: &[Vec2]) -> f32 {
        let n = poly.len();
        if n < 3 {
            return 0.0;
        }
        let mut acc = 0.0;
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            acc += a.x * b.y - b.x * a.y;
        }
        acc * 0.5
    }

    #[test]
    fn clip_half_plane_keeps_only_left_side() {
        let poly = ccw_square(0.0, 0.0, 2.0);
        // Edge along z=0 going from (-3,0) to (3,0). Left side is z > 0.
        let clipped =
            clip_polygon_half_plane(&poly, Vec2::new(-3.0, 0.0), Vec2::new(3.0, 0.0), Side::Left);
        assert!(!clipped.is_empty());
        for v in &clipped {
            assert!(
                v.y >= -1e-3,
                "left-side clip kept vertex with z < 0: {:?}",
                v
            );
        }
    }

    #[test]
    fn subtract_obstacle_outside_polygon_aabb_no_op() {
        let poly = ccw_square(0.0, 0.0, 1.0);
        let obstacle = ccw_square(100.0, 100.0, 1.0);
        let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
        assert_eq!(pieces.len(), 1);
        let in_area = polygon_area_ccw(&poly).abs();
        let out_area = polygon_area_ccw(&pieces[0]).abs();
        assert!(
            (in_area - out_area).abs() < 1e-3,
            "no-op subtract should preserve area, got {} vs {}",
            out_area,
            in_area
        );
    }
}
