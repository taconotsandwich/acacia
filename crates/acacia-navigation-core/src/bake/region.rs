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

use super::NavMeshBakeSettings;
use super::voxelize::{CompactHeightfield, NEIGHBOR_NONE};
use crate::area::AREA_NOT_WALKABLE;

mod remap;

use remap::{chase_remap, relabel};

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

#[cfg(test)]
#[path = "../tests/bake/region/mod.rs"]
mod tests;
