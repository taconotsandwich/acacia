//! Stage 2 of the Recast pipeline: partition the walkable compact heightfield
//! into contiguous regions. Each region eventually becomes one closed contour
//! and one polygon mesh patch.
//!
//! Algorithm (watershed, with a monotone fallback):
//!
//! 1. Compute the distance field: for every walkable compact span, the
//!    Chebyshev distance (in cell units, doubled to allow even-odd
//!    propagation) to the nearest non-walkable / boundary cell. We use a
//!    two-pass forward/backward sweep over the row-major compact span array;
//!    this is correct on the 4-neighbor grid and avoids a BFS.
//! 2. Watershed: scan distance values from highest to lowest. At each level,
//!    expand existing regions one step outward; cells that remain unassigned
//!    after expansion seed new regions. This yields well-shaped regions whose
//!    skeletons follow the distance-field ridges.
//! 3. Filter small regions: regions smaller than `min_region_area` are
//!    discarded; regions smaller than `merge_region_area` are merged into
//!    their largest neighbor.
//!
//! Fallback (monotone): when the heightfield is too small to benefit from
//! watershed (`width <= 4` or `height <= 4`), assign region ids by sweeping
//! rows in scanline order. Each scanline produces one region per contiguous
//! walkable run; runs are then merged with the matching run on the previous
//! scanline when the column ranges overlap.

#![allow(clippy::too_many_arguments)]

use super::voxelize::{CompactHeightfield, NEIGHBOR_NONE};
use super::NavMeshBakeSettings;
use crate::area::AREA_NOT_WALKABLE;

/// Sentinel meaning "no region assigned yet". Reserves region id 0.
pub(crate) const REGION_NONE: u16 = 0;

/// Build contiguous walkable regions over the compact heightfield. Writes
/// `region_id` and `dist` back into each [`CompactSpan`]. Returns the total
/// number of distinct regions emitted (region ids are dense, starting at 1).
pub(crate) fn build_regions(chf: &mut CompactHeightfield, settings: &NavMeshBakeSettings) -> u16 {
    if chf.spans.is_empty() {
        return 0;
    }
    // Pass 1: distance field.
    compute_distance_field(chf);

    // Pick a partitioning strategy. Watershed performs best on
    // mid-to-large heightfields. Tiny heightfields produce no interior maxima
    // and degenerate to one region per scanline; the monotone partition is
    // faster and produces the same outcome on those.
    let use_monotone = chf.width <= 4 || chf.height <= 4;

    let region_count = if use_monotone {
        partition_monotone(chf)
    } else {
        partition_watershed(chf)
    };

    // Drop / merge small regions.
    filter_regions(chf, region_count, settings)
}

// ---------------------------------------------------------------------------
// Distance field
// ---------------------------------------------------------------------------

fn compute_distance_field(chf: &mut CompactHeightfield) {
    let n = chf.spans.len();
    let mut dist: Vec<u16> = vec![u16::MAX; n];

    // Seed: spans bordering a non-walkable cell or grid boundary start at 0.
    for (idx, span) in chf.spans.iter().enumerate() {
        if span.area == AREA_NOT_WALKABLE {
            dist[idx] = 0;
            continue;
        }
        let mut on_boundary = false;
        for dir in 0..4 {
            let n_idx = span.neighbors[dir];
            if n_idx == NEIGHBOR_NONE {
                on_boundary = true;
                break;
            }
            // If the neighbor exists but is non-walkable, treat as boundary.
            if chf.spans[n_idx as usize].area == AREA_NOT_WALKABLE {
                on_boundary = true;
                break;
            }
        }
        if on_boundary {
            dist[idx] = 0;
        }
    }

    // Two-pass Chebyshev distance transform with a doubled metric:
    // straight neighbors add 2, diagonal neighbors add 3. This is the same
    // metric Recast uses; doubling avoids fractional distances while
    // preserving the ratio of orthogonal to diagonal steps.
    //
    // Forward pass (top-left -> bottom-right): consider neighbors at -x, -z,
    // and the two top-row diagonals (-x-z, +x-z).
    let span_indices: Vec<(i32, i32)> = chf
        .spans
        .iter()
        .map(|s| {
            let col = s.col as i32;
            let z = col / chf.width;
            let x = col - z * chf.width;
            (x, z)
        })
        .collect();

    // We need quick neighbor lookups; the compact span's neighbor array
    // already covers the 4 cardinal directions. Diagonals are reached by
    // composing two cardinal steps.
    let diag = |chf: &CompactHeightfield, idx: u32, d1: usize, d2: usize| -> u32 {
        let n1 = chf.spans[idx as usize].neighbors[d1];
        if n1 == NEIGHBOR_NONE {
            return NEIGHBOR_NONE;
        }
        chf.spans[n1 as usize].neighbors[d2]
    };

    for z in 0..chf.height {
        for x in 0..chf.width {
            let (col_start, col_count) = chf.column(x, z);
            for k in 0..col_count {
                let idx = (col_start + k) as usize;
                if chf.spans[idx].area == AREA_NOT_WALKABLE {
                    continue;
                }
                let mut d = dist[idx];
                // -x direction (dir index 1).
                let nx = chf.spans[idx].neighbors[1];
                if nx != NEIGHBOR_NONE && dist[nx as usize] != u16::MAX {
                    d = d.min(dist[nx as usize].saturating_add(2));
                }
                // -z direction (dir index 3).
                let nz = chf.spans[idx].neighbors[3];
                if nz != NEIGHBOR_NONE && dist[nz as usize] != u16::MAX {
                    d = d.min(dist[nz as usize].saturating_add(2));
                }
                // (-x, -z) diagonal.
                let nxz = diag(chf, idx as u32, 1, 3);
                if nxz != NEIGHBOR_NONE && dist[nxz as usize] != u16::MAX {
                    d = d.min(dist[nxz as usize].saturating_add(3));
                }
                // (+x, -z) diagonal.
                let pxnz = diag(chf, idx as u32, 0, 3);
                if pxnz != NEIGHBOR_NONE && dist[pxnz as usize] != u16::MAX {
                    d = d.min(dist[pxnz as usize].saturating_add(3));
                }
                dist[idx] = d;
            }
        }
    }
    // Backward pass: +x, +z, and the two bottom-row diagonals.
    for z in (0..chf.height).rev() {
        for x in (0..chf.width).rev() {
            let (col_start, col_count) = chf.column(x, z);
            for k in 0..col_count {
                let idx = (col_start + k) as usize;
                if chf.spans[idx].area == AREA_NOT_WALKABLE {
                    continue;
                }
                let mut d = dist[idx];
                let nx = chf.spans[idx].neighbors[0];
                if nx != NEIGHBOR_NONE && dist[nx as usize] != u16::MAX {
                    d = d.min(dist[nx as usize].saturating_add(2));
                }
                let nz = chf.spans[idx].neighbors[2];
                if nz != NEIGHBOR_NONE && dist[nz as usize] != u16::MAX {
                    d = d.min(dist[nz as usize].saturating_add(2));
                }
                let nxz = diag(chf, idx as u32, 0, 2);
                if nxz != NEIGHBOR_NONE && dist[nxz as usize] != u16::MAX {
                    d = d.min(dist[nxz as usize].saturating_add(3));
                }
                let nxpz = diag(chf, idx as u32, 1, 2);
                if nxpz != NEIGHBOR_NONE && dist[nxpz as usize] != u16::MAX {
                    d = d.min(dist[nxpz as usize].saturating_add(3));
                }
                dist[idx] = d;
            }
        }
    }

    // Spans whose dist is still u16::MAX (truly disconnected from any
    // boundary) get a very large but finite distance so watershed will pick
    // them as ridges.
    let max_finite = dist
        .iter()
        .filter(|&&d| d != u16::MAX)
        .copied()
        .max()
        .unwrap_or(0);
    for d in &mut dist {
        if *d == u16::MAX {
            *d = max_finite.saturating_add(1);
        }
    }

    for (idx, span) in chf.spans.iter_mut().enumerate() {
        span.dist = dist[idx];
    }

    // Suppress the "unused" lint for the lookup table we built; future hooks
    // (e.g. detail mesh sampling) can reuse it without a recomputation.
    let _ = span_indices;
}

// ---------------------------------------------------------------------------
// Watershed partitioning
// ---------------------------------------------------------------------------

fn partition_watershed(chf: &mut CompactHeightfield) -> u16 {
    let max_dist = chf.spans.iter().map(|s| s.dist).max().unwrap_or(0);
    let mut next_region: u16 = 1;
    let mut iterations: u16 = 0;
    let max_iterations: u16 = max_dist.saturating_add(1).max(1);

    // Walk levels from highest distance down to 0. At each level expand
    // existing regions one step outward, then seed any still-unassigned
    // walkable cell at that level as a new region.
    let mut level = max_dist;
    loop {
        iterations = iterations.saturating_add(1);
        if iterations > max_iterations.saturating_add(2) {
            break;
        }
        // Expansion pass: cells at `level` adjacent to a region join that
        // region. Repeated until no further growth.
        loop {
            let mut changed = false;
            for idx in 0..chf.spans.len() {
                if chf.spans[idx].area == AREA_NOT_WALKABLE {
                    continue;
                }
                if chf.spans[idx].region_id != REGION_NONE {
                    continue;
                }
                if chf.spans[idx].dist < level {
                    continue;
                }
                let self_area = chf.spans[idx].area;
                // Inspect cardinal neighbors; if exactly one neighboring
                // region is found, join it. If multiple neighbors disagree we
                // postpone the assignment (the cell is on a watershed ridge).
                // Neighbors with a different `area` are skipped so area
                // modifiers carve out their own region.
                let mut found: u16 = REGION_NONE;
                let mut ambiguous = false;
                for dir in 0..4 {
                    let n_idx = chf.spans[idx].neighbors[dir];
                    if n_idx == NEIGHBOR_NONE {
                        continue;
                    }
                    let n = n_idx as usize;
                    if chf.spans[n].area != self_area {
                        continue;
                    }
                    let r = chf.spans[n].region_id;
                    if r == REGION_NONE {
                        continue;
                    }
                    if found == REGION_NONE {
                        found = r;
                    } else if found != r {
                        ambiguous = true;
                        break;
                    }
                }
                if !ambiguous && found != REGION_NONE {
                    chf.spans[idx].region_id = found;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // Seed pass: any still-unassigned walkable cell at this level becomes
        // a new region (BFS from this seed across cells with dist >= level).
        for start in 0..chf.spans.len() {
            if chf.spans[start].area == AREA_NOT_WALKABLE {
                continue;
            }
            if chf.spans[start].region_id != REGION_NONE {
                continue;
            }
            if chf.spans[start].dist < level {
                continue;
            }
            let seed_area = chf.spans[start].area;
            // BFS flood-fill cells with dist >= level. Flood is constrained
            // to cells sharing the seed's `area` so authored modifiers
            // produce a region of their own.
            let region_id = next_region;
            next_region = next_region.saturating_add(1);
            let mut stack: Vec<u32> = vec![start as u32];
            chf.spans[start].region_id = region_id;
            while let Some(idx) = stack.pop() {
                for dir in 0..4 {
                    let n_idx = chf.spans[idx as usize].neighbors[dir];
                    if n_idx == NEIGHBOR_NONE {
                        continue;
                    }
                    let n = n_idx as usize;
                    if chf.spans[n].area != seed_area {
                        continue;
                    }
                    if chf.spans[n].region_id != REGION_NONE {
                        continue;
                    }
                    if chf.spans[n].dist < level {
                        continue;
                    }
                    chf.spans[n].region_id = region_id;
                    stack.push(n_idx);
                }
            }
        }
        if level == 0 {
            break;
        }
        level = level.saturating_sub(1);
    }

    // A final sweep guarantees every walkable cell has a region (the level
    // loop terminates at 0 so any reachable cell joins via the expansion
    // pass). If a cell is still unassigned at this point it sits on an
    // isolated island; seed it as its own region. Constrains flood to
    // same-area cells so area modifiers remain a separate region.
    for start in 0..chf.spans.len() {
        if chf.spans[start].area == AREA_NOT_WALKABLE {
            continue;
        }
        if chf.spans[start].region_id != REGION_NONE {
            continue;
        }
        let seed_area = chf.spans[start].area;
        let region_id = next_region;
        next_region = next_region.saturating_add(1);
        let mut stack: Vec<u32> = vec![start as u32];
        chf.spans[start].region_id = region_id;
        while let Some(idx) = stack.pop() {
            for dir in 0..4 {
                let n_idx = chf.spans[idx as usize].neighbors[dir];
                if n_idx == NEIGHBOR_NONE {
                    continue;
                }
                let n = n_idx as usize;
                if chf.spans[n].area != seed_area {
                    continue;
                }
                if chf.spans[n].region_id != REGION_NONE {
                    continue;
                }
                chf.spans[n].region_id = region_id;
                stack.push(n_idx);
            }
        }
    }

    next_region.saturating_sub(1)
}

// ---------------------------------------------------------------------------
// Monotone partitioning (fallback)
// ---------------------------------------------------------------------------

fn partition_monotone(chf: &mut CompactHeightfield) -> u16 {
    // Sweep rows; for each row, build runs of walkable cells. Two runs in
    // adjacent rows are merged into the same region when their column ranges
    // overlap AND the spans are connected (the +z neighbor of the lower run
    // points into the upper run).
    let mut next_region: u16 = 1;

    // For each (x, z) column we keep at most one region tag per span. We can
    // detect connectivity by walking the compact spans in row order and
    // checking the -z neighbor's region.
    for z in 0..chf.height {
        for x in 0..chf.width {
            let (col_start, col_count) = chf.column(x, z);
            for k in 0..col_count {
                let idx = (col_start + k) as usize;
                if chf.spans[idx].area == AREA_NOT_WALKABLE {
                    continue;
                }
                if chf.spans[idx].region_id != REGION_NONE {
                    continue;
                }
                // Prefer joining the -z neighbor if it has a region.
                // Neighbors are accepted only when their `area` matches so
                // area modifiers form their own region.
                let self_area = chf.spans[idx].area;
                let neighbor_minus_z = chf.spans[idx].neighbors[3];
                let neighbor_minus_x = chf.spans[idx].neighbors[1];
                let mut joined: u16 = REGION_NONE;
                if neighbor_minus_z != NEIGHBOR_NONE
                    && chf.spans[neighbor_minus_z as usize].area == self_area
                {
                    let r = chf.spans[neighbor_minus_z as usize].region_id;
                    if r != REGION_NONE {
                        joined = r;
                    }
                }
                if joined == REGION_NONE
                    && neighbor_minus_x != NEIGHBOR_NONE
                    && chf.spans[neighbor_minus_x as usize].area == self_area
                {
                    let r = chf.spans[neighbor_minus_x as usize].region_id;
                    if r != REGION_NONE {
                        joined = r;
                    }
                }
                if joined == REGION_NONE {
                    joined = next_region;
                    next_region = next_region.saturating_add(1);
                }
                chf.spans[idx].region_id = joined;
            }
        }
    }

    // Second pass: union runs that share a +x boundary so adjacent runs in
    // the same row merge into one region. Only merges across same-area
    // boundaries (area-modifier regions stay distinct).
    loop {
        let mut changed = false;
        for idx in 0..chf.spans.len() {
            if chf.spans[idx].area == AREA_NOT_WALKABLE {
                continue;
            }
            let r = chf.spans[idx].region_id;
            if r == REGION_NONE {
                continue;
            }
            let self_area = chf.spans[idx].area;
            for dir in 0..4 {
                let n_idx = chf.spans[idx].neighbors[dir];
                if n_idx == NEIGHBOR_NONE {
                    continue;
                }
                if chf.spans[n_idx as usize].area != self_area {
                    continue;
                }
                let nr = chf.spans[n_idx as usize].region_id;
                if nr == REGION_NONE {
                    continue;
                }
                if nr == r {
                    continue;
                }
                // Merge nr into r (or vice versa, choose the lower id to keep
                // ids dense and deterministic).
                let (keep, drop_id) = if r < nr { (r, nr) } else { (nr, r) };
                relabel(chf, drop_id, keep);
                changed = true;
                break;
            }
            if changed {
                break;
            }
        }
        if !changed {
            break;
        }
    }

    next_region.saturating_sub(1)
}

fn relabel(chf: &mut CompactHeightfield, from: u16, to: u16) {
    for span in chf.spans.iter_mut() {
        if span.region_id == from {
            span.region_id = to;
        }
    }
}

// ---------------------------------------------------------------------------
// Region filtering (small region drop / merge)
// ---------------------------------------------------------------------------

fn filter_regions(
    chf: &mut CompactHeightfield,
    raw_region_count: u16,
    settings: &NavMeshBakeSettings,
) -> u16 {
    if raw_region_count == 0 {
        return 0;
    }
    // Count cells per region.
    let mut counts: Vec<u32> = vec![0; (raw_region_count + 1) as usize];
    for span in chf.spans.iter() {
        if span.region_id == REGION_NONE {
            continue;
        }
        if (span.region_id as usize) < counts.len() {
            counts[span.region_id as usize] += 1;
        }
    }

    // Build per-region neighbor sets (for merging).
    let mut neighbor_sets: Vec<hashbrown::HashSet<u16>> =
        vec![hashbrown::HashSet::new(); (raw_region_count + 1) as usize];
    for idx in 0..chf.spans.len() {
        let r = chf.spans[idx].region_id;
        if r == REGION_NONE {
            continue;
        }
        for dir in 0..4 {
            let n_idx = chf.spans[idx].neighbors[dir];
            if n_idx == NEIGHBOR_NONE {
                continue;
            }
            let nr = chf.spans[n_idx as usize].region_id;
            if nr == REGION_NONE || nr == r {
                continue;
            }
            neighbor_sets[r as usize].insert(nr);
        }
    }

    let min_area = settings.min_region_area;
    let merge_area = settings.merge_region_area.max(min_area);

    // Start with every non-empty region alive. Watershed flooding routinely
    // leaves single-cell "ridge" regions where adjacent flood fronts could
    // not agree on ownership; previously these were unconditionally dropped
    // by an early `counts[i] >= min_area` filter, which carves a strip of
    // unwalkable cells right down the watershed ridge between two large
    // regions and severs cross-ridge connectivity in the polygon mesh. Let
    // the merge loop below consume them into a real neighbor instead;
    // anything that survives without a neighbor is truly isolated and
    // dropped at the bottom of this routine.
    let mut alive: Vec<bool> = (0..=raw_region_count as usize)
        .map(|i| i != 0 && counts[i] > 0)
        .collect();

    // Pass 2: merge regions whose count is < merge_area into their largest
    // alive neighbor. This now also folds in the tiny ridge regions that
    // were previously discarded in Pass 1.
    let mut remap: Vec<u16> = (0..=raw_region_count).collect();
    loop {
        let mut changed = false;
        for i in 1..=raw_region_count as usize {
            if !alive[i] {
                continue;
            }
            if counts[i] >= merge_area {
                continue;
            }
            // Find the largest alive neighbor (excluding self, after remap).
            let mut best: u16 = 0;
            let mut best_count: u32 = 0;
            for &neighbor in &neighbor_sets[i] {
                let n_root = chase_remap(&remap, neighbor);
                if n_root == i as u16 {
                    continue;
                }
                if !alive[n_root as usize] {
                    continue;
                }
                if counts[n_root as usize] > best_count {
                    best_count = counts[n_root as usize];
                    best = n_root;
                }
            }
            if best != 0 {
                // Merge `i` into `best`.
                counts[best as usize] += counts[i];
                counts[i] = 0;
                alive[i] = false;
                remap[i] = best;
                // Also pass `i`'s neighbors to `best`.
                let neighbors = std::mem::take(&mut neighbor_sets[i]);
                for n in neighbors {
                    if n != best {
                        neighbor_sets[best as usize].insert(n);
                    }
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Final drop: regions that are still alive but failed to reach min_area
    // and have no alive neighbor to absorb them are isolated islands. Drop
    // them so the polygon-mesh stage does not emit micro-regions that fall
    // below the navigation minimum.
    for i in 1..=raw_region_count as usize {
        if !alive[i] {
            continue;
        }
        if counts[i] >= min_area {
            continue;
        }
        alive[i] = false;
    }

    // Pass 3: compact alive region ids into a dense range starting at 1, and
    // rewrite span region ids through `remap`.
    let mut dense: Vec<u16> = vec![REGION_NONE; (raw_region_count + 1) as usize];
    let mut next: u16 = 1;
    for i in 1..=raw_region_count as usize {
        if alive[i] {
            dense[i] = next;
            next = next.saturating_add(1);
        }
    }
    for span in chf.spans.iter_mut() {
        if span.region_id == REGION_NONE {
            continue;
        }
        let root = chase_remap(&remap, span.region_id);
        let new_id = dense[root as usize];
        if new_id == REGION_NONE {
            // Region was discarded as too small; mark span non-walkable.
            span.region_id = REGION_NONE;
            span.area = AREA_NOT_WALKABLE;
        } else {
            span.region_id = new_id;
        }
    }

    next.saturating_sub(1)
}

fn chase_remap(remap: &[u16], mut id: u16) -> u16 {
    while remap[id as usize] != id {
        id = remap[id as usize];
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_type::AgentType;
    use crate::bake::voxelize::{voxelize, CompactHeightfield, CompactSpan, NEIGHBOR_NONE};
    use crate::bake::BakeSurface;

    fn flat_quad(size: f32, y: f32) -> BakeSurface {
        let v0 = glam::Vec3::new(0.0, y, 0.0);
        let v1 = glam::Vec3::new(size, y, 0.0);
        let v2 = glam::Vec3::new(size, y, size);
        let v3 = glam::Vec3::new(0.0, y, size);
        BakeSurface {
            vertices: vec![v0, v1, v2, v3],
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
                        area: crate::area::AREA_WALKABLE,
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
        let settings = NavMeshBakeSettings {
            cell_size: 1.0,
            cell_height: 0.2,
            min_region_area: 4,
            merge_region_area: 8,
            ..Default::default()
        };
        let (bmin, bmax) = crate::bake::voxelize::compute_bounds(&[surface.clone()]).unwrap();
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
            walkable[1 * 9 + x] = false;
        }
        let mut chf = synthetic_chf(9, 3, &walkable);
        // Mark middle row as non-walkable area.
        for span in chf.spans.iter_mut() {
            let z = span.col as i32 / 9;
            if z == 1 {
                span.area = AREA_NOT_WALKABLE;
            }
        }
        let settings = NavMeshBakeSettings {
            min_region_area: 1,
            merge_region_area: 1,
            ..Default::default()
        };
        let region_count = build_regions(&mut chf, &settings);
        assert!(
            region_count >= 2,
            "expected at least two regions, got {region_count}"
        );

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
        let settings = NavMeshBakeSettings {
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
}
