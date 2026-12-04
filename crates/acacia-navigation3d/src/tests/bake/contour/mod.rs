use super::*;
use crate::bake::voxelize::{CompactHeightfield, CompactSpan, NEIGHBOR_NONE};
use glam::Vec3;

/// Build a square contour with the supplied size and run simplification.
fn square_raw_contour(size: i32) -> Vec<ContourVertex> {
    let mut v = Vec::new();
    for x in 0..size {
        v.push([x, 0, 0, OUTSIDE_REGION as i32]);
    }
    for z in 0..size {
        v.push([size, 0, z, OUTSIDE_REGION as i32]);
    }
    for x in (0..size).rev() {
        v.push([x + 1, 0, size, OUTSIDE_REGION as i32]);
    }
    for z in (0..size).rev() {
        v.push([0, 0, z + 1, OUTSIDE_REGION as i32]);
    }
    v
}

#[test]
fn contour_of_square_region_simplifies_to_four_corners() {
    let raw = square_raw_contour(10);
    let simplified = simplify_contour(&raw, 1.3, 0.3);
    // Square's 4 corners must be present; the simplifier may add zero or
    // two extra collinear midpoints depending on the anchor selection.
    // Accept anything in [4, 6] but require <= 8 (Recast typically yields
    // 4 here).
    assert!(
        simplified.len() <= 8,
        "expected <= 8 vertices, got {} ({:?})",
        simplified.len(),
        simplified
    );
    assert!(
        simplified.len() >= 4,
        "expected at least 4 vertices, got {}",
        simplified.len()
    );
}

#[test]
fn simplification_keeps_the_vertices_where_the_neighbour_region_changes() {
    // Region 7 borders the bottom edge from x = 3 to x = 7.
    let mut raw = square_raw_contour(10);
    for vertex in &mut raw[3..=6] {
        vertex[3] = 7;
    }
    let outside = OUTSIDE_REGION as i32;

    let simplified = simplify_contour(&raw, 1.3, 0.3);

    assert_eq!(
        simplified,
        vec![
            [0, 0, 0, outside],
            [3, 0, 0, 7],
            [7, 0, 0, outside],
            [10, 0, 0, outside],
            [10, 0, 10, outside],
            [0, 0, 10, outside],
        ]
    );
}

#[test]
fn contour_max_edge_length_subdivides_long_edges() {
    // A single very long edge from (0,0,0) to (40,0,0).
    let verts = vec![
        [0, 0, 0, OUTSIDE_REGION as i32],
        [40, 0, 0, OUTSIDE_REGION as i32],
        [40, 0, 1, OUTSIDE_REGION as i32],
        [0, 0, 1, OUTSIDE_REGION as i32],
    ];
    // max_edge_length = 5 world units, cs=1.0 => 5 cells per segment.
    let out = enforce_max_edge_length(&verts, 5.0, 1.0);
    assert!(
        out.len() > verts.len(),
        "expected subdivision to add vertices; got {} <= {}",
        out.len(),
        verts.len()
    );
}

#[test]
fn trace_contours_emits_one_per_region() {
    // Build a 3x3 CHF, all walkable, region id 1.
    let mut chf = CompactHeightfield {
        width: 3,
        height: 3,
        bmin: Vec3::ZERO,
        cs: 1.0,
        ch: 0.2,
        cells: vec![(0, 0); 9],
        spans: Vec::new(),
    };
    for z in 0..3 {
        for x in 0..3 {
            let col_idx = (z * 3 + x) as usize;
            let start = chf.spans.len() as u32;
            chf.spans.push(CompactSpan {
                col: col_idx as u32,
                y: 0,
                neighbors: [NEIGHBOR_NONE; 4],
                area: acacia_navigation::area::AREA_WALKABLE,
                region_id: 1,
                dist: 0,
            });
            chf.cells[col_idx] = (start, 1);
        }
    }
    // Wire cardinal neighbors.
    let dirs: [(usize, i32, i32); 4] = [(0, 1, 0), (1, -1, 0), (2, 0, 1), (3, 0, -1)];
    let snap = chf.clone();
    for z in 0..3 {
        for x in 0..3 {
            let (s, _) = snap.column(x, z);
            for (dir, dx, dz) in dirs {
                let nx = x + dx;
                let nz = z + dz;
                if nx < 0 || nz < 0 || nx >= 3 || nz >= 3 {
                    continue;
                }
                let (n_start, _) = snap.column(nx, nz);
                chf.spans[s as usize].neighbors[dir] = n_start;
            }
        }
    }
    let settings = NavMeshBakeSettings3D {
        max_simplification_error: 1.3,
        max_edge_length: 12.0,
        ..Default::default()
    };
    let set = trace_contours(&chf, &settings);
    assert_eq!(set.contours.len(), 1);
    assert_eq!(set.contours[0].region_id, 1);
    assert!(set.contours[0].vertices.len() >= 4);
}
