use super::*;
use crate::bake::BakeSurface;
use crate::bake::voxelize::{CompactHeightfield, CompactSpan, NEIGHBOR_NONE, voxelize};
use acacia_core::engine::ToScript;
use acacia_navigation::agent_type::AgentType;

fn flat_quad(size: f32, y: f32) -> BakeSurface {
    let v0 = glam::Vec3::new(0.0, y, 0.0);
    let v1 = glam::Vec3::new(size, y, 0.0);
    let v2 = glam::Vec3::new(size, y, size);
    let v3 = glam::Vec3::new(0.0, y, size);
    BakeSurface {
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding in glam's right-handed coordinate system.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

/// Build a minimal CompactHeightfield by hand. Used to validate region
/// behavior in isolation from the full voxelize pipeline.
fn synthetic_chf(width: i32, height: i32, walkable: &[bool]) -> CompactHeightfield {
    assert_eq!(walkable.len(), (width * height) as usize);
    let mut chf = CompactHeightfield {
        width,
        height,
        bmin: glam::Vec3::ZERO,
        cs: 1.0,
        ch: 0.2,
        cells: vec![(0, 0); (width * height) as usize],
        spans: Vec::new(),
    };
    for z in 0..height {
        for x in 0..width {
            let col_idx = (z * width + x) as usize;
            let start = chf.spans.len() as u32;
            if walkable[col_idx] {
                chf.spans.push(CompactSpan {
                    col: col_idx as u32,
                    y: 0,
                    neighbors: [NEIGHBOR_NONE; 4],
                    area: acacia_navigation::area::AREA_WALKABLE,
                    region_id: 0,
                    dist: 0,
                });
                chf.cells[col_idx] = (start, 1);
            } else {
                chf.cells[col_idx] = (start, 0);
            }
        }
    }
    // Wire cardinal neighbors based on adjacency.
    let snap = chf.clone();
    for z in 0..height {
        for x in 0..width {
            let (col_start, col_count) = snap.column(x, z);
            if col_count == 0 {
                continue;
            }
            let span_index = col_start;
            let dirs: [(usize, i32, i32); 4] = [(0, 1, 0), (1, -1, 0), (2, 0, 1), (3, 0, -1)];
            for (dir, dx, dz) in dirs {
                let nx = x + dx;
                let nz = z + dz;
                if nx < 0 || nz < 0 || nx >= width || nz >= height {
                    continue;
                }
                let (n_start, n_count) = snap.column(nx, nz);
                if n_count > 0 {
                    chf.spans[span_index as usize].neighbors[dir] = n_start;
                }
            }
        }
    }
    chf
}

#[test]
fn region_build_on_flat_grid_produces_single_region() {
    // 10x10 flat quad voxelized at cs=1.0 should produce one big region.
    let surface = flat_quad(10.0, 0.0);
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        ..Default::default()
    };
    let (bmin, bmax) = crate::bake::voxelize::compute_bounds(std::slice::from_ref(&surface)).unwrap();
    let (_hf, mut chf) = voxelize(&[surface], &[], &agent, &settings, bmin, bmax);
    let region_count = build_regions(&mut chf, &settings);
    assert_eq!(region_count, 1, "expected exactly one region on flat grid");

    let unique: hashbrown::HashSet<u16> = chf.spans.iter().map(|s| s.region_id).collect();
    // All assigned spans should share the same region id.
    let nonzero: Vec<_> = unique.into_iter().filter(|&r| r != 0).collect();
    assert_eq!(nonzero.len(), 1);
}

#[test]
fn region_build_on_split_grid_produces_two_regions() {
    // 9x3 grid, middle row non-walkable -> top and bottom halves are
    // disconnected.
    let mut walkable = vec![true; 27];
    for x in 0..9 {
        walkable[9 + x] = false;
    }
    let mut chf = synthetic_chf(9, 3, &walkable);
    // Mark middle row as non-walkable area.
    for span in chf.spans.iter_mut() {
        let z = span.col as i32 / 9;
        if z == 1 {
            span.area = AREA_NOT_WALKABLE;
        }
    }
    let settings = NavMeshBakeSettings3D {
        min_region_area: 1,
        merge_region_area: 1,
        ..Default::default()
    };
    let region_count = build_regions(&mut chf, &settings);
    assert!(region_count >= 2, "expected at least two regions, got {region_count}");

    let mut unique = hashbrown::HashSet::new();
    for span in &chf.spans {
        if span.region_id != REGION_NONE {
            unique.insert(span.region_id);
        }
    }
    assert!(
        unique.len() >= 2,
        "expected two distinct region ids, got {}",
        unique.len()
    );
}

#[test]
fn region_merge_drops_tiny_regions() {
    // 1x9 strip; cells 0-1 form a tiny "island" by themselves; cells 3-8
    // form a larger region. Separator at column 2.
    let walkable = vec![true, true, false, true, true, true, true, true, true];
    let mut chf = synthetic_chf(9, 1, &walkable);
    for span in chf.spans.iter_mut() {
        let x = span.col as i32;
        if x == 2 {
            span.area = AREA_NOT_WALKABLE;
        }
    }
    let settings = NavMeshBakeSettings3D {
        min_region_area: 4, // tiny region (2 cells) discarded
        merge_region_area: 4,
        ..Default::default()
    };
    let region_count = build_regions(&mut chf, &settings);
    assert_eq!(region_count, 1, "expected the tiny region to be dropped");

    // The two-cell region must have been discarded (its cells marked
    // non-walkable).
    let mut discarded = 0;
    for span in &chf.spans {
        let x = span.col as i32;
        if x < 2 && span.area == AREA_NOT_WALKABLE {
            discarded += 1;
        }
    }
    assert_eq!(discarded, 2);
}

#[test]
fn distance_field_counts_two_per_straight_step_and_three_per_diagonal_step() {
    // A 9x9 floor with one hole in the middle. Spans next to the hole or
    // the grid edge are the boundary, at distance 0.
    let size = 9;
    let mut walkable = vec![true; (size * size) as usize];
    walkable[(4 * size + 4) as usize] = false;
    let mut chf = synthetic_chf(size, size, &walkable);

    compute_distance_field(&mut chf);

    let cell = |span: &CompactSpan| (span.col as i32 % size, span.col as i32 / size);
    let boundary: Vec<(i32, i32)> = chf
        .spans
        .iter()
        .filter(|span| span.neighbors.contains(&NEIGHBOR_NONE))
        .map(cell)
        .collect();
    for span in &chf.spans {
        let (x, z) = cell(span);
        let nearest = boundary
            .iter()
            .map(|&(bx, bz)| {
                let (dx, dz) = ((x - bx).abs(), (z - bz).abs());
                3 * dx.min(dz) + 2 * (dx.max(dz) - dx.min(dz))
            })
            .min()
            .expect("the grid has a boundary");
        assert_eq!(i32::from(span.dist), nearest, "span at ({x}, {z})");
    }
}
