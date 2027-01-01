//! Dimension-neutral auto-tile matching, scoring, and deterministic weighted
//! candidate selection shared by `acacia-tilemap` (2D) and `acacia-tilemap3d` (3D).

use acacia_core::SeededRandom;

use crate::auto_tile::{
    AutoTile, AutoTileError, AutoTileMode, AutoTileSet, PEERING_SLOTS_4_SIDED, PEERING_SLOTS_HEX, is_slot_active,
};
use crate::grid::GridKind;

/// Whether a set's tiles carry an explicit center terrain (`Centered`) or only
/// boundary peering bits (`Boundary`), inferred from the tiles belonging to
/// that set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoTileSetKind {
    Empty,
    Centered,
    Boundary,
}

/// Snapshot of one cell's auto-tile state prior to an edit batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellSnapshot {
    /// Whether this cell currently holds a tile belonging to the target set.
    pub in_set: bool,
    /// Center terrain of the cell's tile (when `in_set` and the set is centered).
    pub terrain: Option<u8>,
    /// Transformed horizontal peering bits of the cell's tile (when `in_set`).
    pub peering: [Option<u8>; PEERING_SLOTS_4_SIDED],
    /// Transformed `+Y` peering bit (3D only, when `in_set`).
    pub above: Option<u8>,
    /// Transformed `-Y` peering bit (3D only, when `in_set`).
    pub below: Option<u8>,
}

/// One candidate tile plus its transformed peering pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoTileCandidate<T: Copy> {
    pub tile_id: u32,
    pub transform: T,
    pub is_identity: bool,
    pub terrain: Option<u8>,
    pub peering: [Option<u8>; PEERING_SLOTS_4_SIDED],
    pub above: Option<u8>,
    pub below: Option<u8>,
    pub weight: f32,
}

/// Target pattern and unmatched-slot fallback computed for a single cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRequirement {
    pub required_center: Option<u8>,
    pub required_peering: [Option<u8>; PEERING_SLOTS_4_SIDED],
    pub required_above: Option<u8>,
    pub required_below: Option<u8>,
    pub is_painted: bool,
    pub fallback_peering: [Option<u8>; PEERING_SLOTS_4_SIDED],
    pub fallback_above: Option<u8>,
    pub fallback_below: Option<u8>,
}

/// Neighborhood context of one cell being solved.
#[derive(Debug, Clone, Copy)]
pub struct NeighborContext {
    pub grid_kind: GridKind,
    pub mode: AutoTileMode,
    pub is_3d: bool,
    pub set_kind: AutoTileSetKind,
    pub is_erase: bool,
    pub is_painted: bool,
    pub painted_terrain: Option<u8>,
    pub self_snapshot: CellSnapshot,
    pub neighbors: [CellSnapshot; PEERING_SLOTS_4_SIDED],
    pub neighbors_in_batch: [bool; PEERING_SLOTS_4_SIDED],
    pub above: CellSnapshot,
    pub above_in_batch: bool,
    pub below: CellSnapshot,
    pub below_in_batch: bool,
}

/// Classify a set from the `AutoTile` metadata of tiles belonging to it.
pub fn classify_set(tiles: impl IntoIterator<Item = AutoTile>) -> AutoTileSetKind {
    match tiles.into_iter().next() {
        None => AutoTileSetKind::Empty,
        Some(first) if first.terrain.is_some() => AutoTileSetKind::Centered,
        Some(_) => AutoTileSetKind::Boundary,
    }
}

/// Validate `set` index for `erase_auto_tile(s)`.
pub fn check_set_index(sets: &[AutoTileSet], set: u32) -> Result<&AutoTileSet, AutoTileError> {
    sets.get(set as usize)
        .ok_or(AutoTileError::SetOutOfRange { set, count: sets.len() })
}

/// Validate `set`, `terrain`, and that at least one tile of `set` can stand
/// for `terrain` (checked before mutating any cell or bounds).
pub fn check_set_and_terrain<'a, T: Copy>(
    sets: &'a [AutoTileSet],
    set: u32,
    terrain: u32,
    candidates: &[AutoTileCandidate<T>],
    is_hex: bool,
    is_3d: bool,
) -> Result<(&'a AutoTileSet, AutoTileSetKind, u8), AutoTileError> {
    let set_def = check_set_index(sets, set)?;
    if (terrain as usize) >= set_def.terrains.len() {
        return Err(AutoTileError::TerrainOutOfRange {
            set,
            terrain,
            count: set_def.terrains.len(),
        });
    }
    let terrain_u8 = terrain as u8;
    let Some(first) = candidates.first() else {
        return Err(AutoTileError::NoTile { set, terrain });
    };
    let kind = if first.terrain.is_some() {
        AutoTileSetKind::Centered
    } else {
        AutoTileSetKind::Boundary
    };
    let has_tile = match kind {
        AutoTileSetKind::Empty => false,
        AutoTileSetKind::Centered => candidates.iter().any(|c| c.terrain == Some(terrain_u8)),
        AutoTileSetKind::Boundary => candidates
            .iter()
            .any(|c| candidate_has_active_terrain(c, set_def.mode, is_hex, is_3d, terrain_u8)),
    };
    if !has_tile {
        return Err(AutoTileError::NoTile { set, terrain });
    }
    Ok((set_def, kind, terrain_u8))
}

/// The two side neighbor indices (`0..4`) that enclose 4-sided corner slot
/// `corner_slot` (`4..8`) on `grid_kind`.
pub const fn enclosing_sides_4(grid_kind: GridKind, corner_slot: usize) -> (usize, usize) {
    let k = corner_slot - 4;
    match grid_kind {
        GridKind::Square => (k, (k + 1) % 4),
        GridKind::Isometric | GridKind::Staggered(_) | GridKind::Hexagonal(_) => ((k + 3) % 4, k),
    }
}

/// The two side neighbor indices (`0..6`) that enclose hexagonal vertex slot
/// `vertex_slot` (`0..6`).
pub const fn enclosing_sides_hex(vertex_slot: usize) -> (usize, usize) {
    (vertex_slot, (vertex_slot + 1) % PEERING_SLOTS_HEX)
}

/// Number of horizontal neighbors that form the update ring around an edited
/// cell for `(grid_kind, mode)`.
pub const fn horizontal_ring_count(grid_kind: GridKind, mode: AutoTileMode) -> usize {
    match grid_kind {
        GridKind::Hexagonal(_) => PEERING_SLOTS_HEX,
        GridKind::Square | GridKind::Isometric | GridKind::Staggered(_) => match mode {
            AutoTileMode::Sides => 4,
            AutoTileMode::Corners | AutoTileMode::CornersAndSides => PEERING_SLOTS_4_SIDED,
        },
    }
}

/// Compute the required peering pattern and unmatched-slot fallback for one
/// cell from its pre-edit neighborhood snapshot and the edited batch `P`.
pub fn compute_requirement(ctx: &NeighborContext) -> CellRequirement {
    let is_hex = matches!(ctx.grid_kind, GridKind::Hexagonal(_));
    match ctx.set_kind {
        AutoTileSetKind::Centered => compute_centered_requirement(ctx, is_hex),
        AutoTileSetKind::Boundary | AutoTileSetKind::Empty => compute_boundary_requirement(ctx, is_hex),
    }
}

/// Context parameters for [`pick_candidate`].
#[derive(Debug, Clone, Copy)]
pub struct PickParams<'a> {
    pub set_def: &'a AutoTileSet,
    pub set_kind: AutoTileSetKind,
    pub is_hex: bool,
    pub is_3d: bool,
    pub map_seed: u64,
    pub set: u32,
    pub cell: [i32; 3],
}

/// Select the winning candidate for `cell` according to the scoring rules and
/// deterministic weighted tie-breaking seeded from `(map_seed, set, cell)`.
pub fn pick_candidate<'a, T: Copy>(
    candidates: &'a [AutoTileCandidate<T>],
    req: &CellRequirement,
    params: &PickParams<'_>,
) -> Option<&'a AutoTileCandidate<T>> {
    let PickParams {
        set_def,
        set_kind,
        is_hex,
        is_3d,
        map_seed,
        set,
        cell,
    } = *params;
    let eligible: Vec<&AutoTileCandidate<T>> = candidates
        .iter()
        .filter(|cand| match set_kind {
            AutoTileSetKind::Centered => cand.terrain == req.required_center,
            AutoTileSetKind::Boundary => true,
            AutoTileSetKind::Empty => false,
        })
        .collect();
    if eligible.is_empty() {
        return None;
    }

    let has_exact = eligible
        .iter()
        .any(|cand| is_exact_match(cand, req, set_def.mode, is_hex, is_3d));
    let skip_match_counts = set_kind == AutoTileSetKind::Boundary
        && set_def.mode == AutoTileMode::Corners
        && req.is_painted
        && !has_some_required(req, set_def.mode, is_hex, is_3d)
        && !has_exact;

    let mut best_score = None;
    let mut tied: Vec<&AutoTileCandidate<T>> = Vec::new();
    for cand in eligible {
        let score = score_candidate(cand, req, set_def, is_hex, is_3d, skip_match_counts);
        match best_score {
            None => {
                best_score = Some(score);
                tied.push(cand);
            }
            Some(best) if score > best => {
                best_score = Some(score);
                tied.clear();
                tied.push(cand);
            }
            Some(best) if score == best => tied.push(cand),
            Some(_) => {}
        }
    }

    if tied.len() == 1 {
        return Some(tied[0]);
    }
    let total_weight: f64 = tied.iter().map(|cand| f64::from(cand.weight)).sum();
    let seed = auto_tile_cell_seed(map_seed, set, cell);
    let draw = f64::from(SeededRandom::new(seed).value()) * total_weight;
    let mut acc = 0.0_f64;
    for cand in &tied {
        acc += f64::from(cand.weight);
        if draw < acc {
            return Some(*cand);
        }
    }
    tied.last().copied()
}

/// Deterministic cell seed mixed through `acacia_core::SeededRandom` (SplitMix64).
pub fn auto_tile_cell_seed(map_seed: u64, set: u32, cell: [i32; 3]) -> u64 {
    let mut rng = SeededRandom::new(map_seed ^ 0x9E37_79B9_7F4A_7C15);
    for value in [
        u64::from(set),
        u64::from(cell[0] as u32),
        u64::from(cell[1] as u32),
        u64::from(cell[2] as u32),
    ] {
        let mixed = rng.next_u64() ^ value;
        rng.set_state(mixed);
    }
    rng.next_u64()
}

fn candidate_has_active_terrain<T: Copy>(
    cand: &AutoTileCandidate<T>,
    mode: AutoTileMode,
    is_hex: bool,
    is_3d: bool,
    terrain: u8,
) -> bool {
    for slot in 0..PEERING_SLOTS_4_SIDED {
        if is_slot_active(mode, is_hex, slot) && cand.peering[slot] == Some(terrain) {
            return true;
        }
    }
    is_3d && (cand.above == Some(terrain) || cand.below == Some(terrain))
}

fn is_side_slot(mode: AutoTileMode, is_hex: bool, slot: usize) -> bool {
    if is_hex {
        slot < PEERING_SLOTS_HEX && matches!(mode, AutoTileMode::Sides | AutoTileMode::CornersAndSides)
    } else {
        slot < 4 && matches!(mode, AutoTileMode::Sides | AutoTileMode::CornersAndSides)
    }
}

fn is_corner_slot(mode: AutoTileMode, is_hex: bool, slot: usize) -> bool {
    if is_hex {
        slot < PEERING_SLOTS_HEX && mode == AutoTileMode::Corners
    } else {
        (4..PEERING_SLOTS_4_SIDED).contains(&slot)
            && matches!(mode, AutoTileMode::Corners | AutoTileMode::CornersAndSides)
    }
}

fn compute_centered_requirement(ctx: &NeighborContext, is_hex: bool) -> CellRequirement {
    let eff = |snap: CellSnapshot, in_batch: bool| -> Option<u8> {
        if in_batch {
            if ctx.is_erase { None } else { ctx.painted_terrain }
        } else if snap.in_set {
            snap.terrain
        } else {
            None
        }
    };
    let required_center = eff(ctx.self_snapshot, ctx.is_painted);
    let mut required_peering = [None; PEERING_SLOTS_4_SIDED];
    let mut fallback_peering = [None; PEERING_SLOTS_4_SIDED];

    for slot in 0..PEERING_SLOTS_4_SIDED {
        if !is_slot_active(ctx.mode, is_hex, slot) {
            continue;
        }
        if is_side_slot(ctx.mode, is_hex, slot) {
            required_peering[slot] = eff(ctx.neighbors[slot], ctx.neighbors_in_batch[slot]);
            fallback_peering[slot] = fallback_slot(ctx, ctx.neighbors_in_batch[slot], ctx.self_snapshot.peering[slot]);
        } else if is_hex {
            let (s1, s2) = enclosing_sides_hex(slot);
            let t1 = eff(ctx.neighbors[s1], ctx.neighbors_in_batch[s1]);
            let t2 = eff(ctx.neighbors[s2], ctx.neighbors_in_batch[s2]);
            required_peering[slot] = match (t1, t2) {
                (Some(a), Some(b)) if a == b => Some(a),
                (Some(a), Some(b)) if Some(a) == required_center => Some(b),
                (Some(a), Some(b)) if Some(b) == required_center => Some(a),
                (Some(a), Some(_)) => Some(a),
                _ => None,
            };
            let touches_batch = ctx.neighbors_in_batch[s1] || ctx.neighbors_in_batch[s2];
            fallback_peering[slot] = fallback_slot(ctx, touches_batch, ctx.self_snapshot.peering[slot]);
        } else {
            let (s1, s2) = enclosing_sides_4(ctx.grid_kind, slot);
            let t1 = eff(ctx.neighbors[s1], ctx.neighbors_in_batch[s1]);
            let t2 = eff(ctx.neighbors[s2], ctx.neighbors_in_batch[s2]);
            let td = eff(ctx.neighbors[slot], ctx.neighbors_in_batch[slot]);
            required_peering[slot] = if t1.is_some() && t2.is_some() && td.is_some() {
                td
            } else {
                None
            };
            let touches_batch =
                ctx.neighbors_in_batch[s1] || ctx.neighbors_in_batch[s2] || ctx.neighbors_in_batch[slot];
            fallback_peering[slot] = fallback_slot(ctx, touches_batch, ctx.self_snapshot.peering[slot]);
        }
    }

    let (required_above, fallback_above, required_below, fallback_below) = if ctx.is_3d {
        (
            eff(ctx.above, ctx.above_in_batch),
            fallback_slot(ctx, ctx.above_in_batch, ctx.self_snapshot.above),
            eff(ctx.below, ctx.below_in_batch),
            fallback_slot(ctx, ctx.below_in_batch, ctx.self_snapshot.below),
        )
    } else {
        (None, None, None, None)
    };

    CellRequirement {
        required_center,
        required_peering,
        required_above,
        required_below,
        is_painted: ctx.is_painted,
        fallback_peering,
        fallback_above,
        fallback_below,
    }
}

fn compute_boundary_requirement(ctx: &NeighborContext, is_hex: bool) -> CellRequirement {
    let in_set_after = |snap: CellSnapshot, in_batch: bool| -> bool {
        if ctx.is_erase {
            !in_batch && snap.in_set
        } else {
            in_batch || snap.in_set
        }
    };

    let mut required_peering = [None; PEERING_SLOTS_4_SIDED];
    let mut fallback_peering = [None; PEERING_SLOTS_4_SIDED];

    for slot in 0..PEERING_SLOTS_4_SIDED {
        if !is_slot_active(ctx.mode, is_hex, slot) {
            continue;
        }
        let (any_outside, any_in_batch) = if is_side_slot(ctx.mode, is_hex, slot) {
            (
                !in_set_after(ctx.neighbors[slot], ctx.neighbors_in_batch[slot]),
                ctx.neighbors_in_batch[slot],
            )
        } else if is_hex {
            let (s1, s2) = enclosing_sides_hex(slot);
            (
                !in_set_after(ctx.neighbors[s1], ctx.neighbors_in_batch[s1])
                    || !in_set_after(ctx.neighbors[s2], ctx.neighbors_in_batch[s2]),
                ctx.neighbors_in_batch[s1] || ctx.neighbors_in_batch[s2],
            )
        } else {
            let (s1, s2) = enclosing_sides_4(ctx.grid_kind, slot);
            (
                !in_set_after(ctx.neighbors[s1], ctx.neighbors_in_batch[s1])
                    || !in_set_after(ctx.neighbors[s2], ctx.neighbors_in_batch[s2])
                    || !in_set_after(ctx.neighbors[slot], ctx.neighbors_in_batch[slot]),
                ctx.neighbors_in_batch[s1] || ctx.neighbors_in_batch[s2] || ctx.neighbors_in_batch[slot],
            )
        };

        let existing = ctx.self_snapshot.peering[slot];
        required_peering[slot] = if any_outside {
            None
        } else if ctx.is_painted || any_in_batch {
            ctx.painted_terrain
        } else {
            existing
        };
        fallback_peering[slot] = fallback_slot(ctx, any_in_batch, existing);
    }

    let (required_above, fallback_above, required_below, fallback_below) = if ctx.is_3d {
        let req_above = if !in_set_after(ctx.above, ctx.above_in_batch) {
            None
        } else if ctx.is_painted || ctx.above_in_batch {
            ctx.painted_terrain
        } else {
            ctx.self_snapshot.above
        };
        let req_below = if !in_set_after(ctx.below, ctx.below_in_batch) {
            None
        } else if ctx.is_painted || ctx.below_in_batch {
            ctx.painted_terrain
        } else {
            ctx.self_snapshot.below
        };
        (
            req_above,
            fallback_slot(ctx, ctx.above_in_batch, ctx.self_snapshot.above),
            req_below,
            fallback_slot(ctx, ctx.below_in_batch, ctx.self_snapshot.below),
        )
    } else {
        (None, None, None, None)
    };

    CellRequirement {
        required_center: None,
        required_peering,
        required_above,
        required_below,
        is_painted: ctx.is_painted,
        fallback_peering,
        fallback_above,
        fallback_below,
    }
}

fn fallback_slot(ctx: &NeighborContext, touches_batch: bool, existing: Option<u8>) -> Option<u8> {
    if ctx.is_painted || (!ctx.is_erase && touches_batch) {
        ctx.painted_terrain
    } else {
        existing
    }
}

fn has_some_required(req: &CellRequirement, mode: AutoTileMode, is_hex: bool, is_3d: bool) -> bool {
    for slot in 0..PEERING_SLOTS_4_SIDED {
        if is_slot_active(mode, is_hex, slot) && req.required_peering[slot].is_some() {
            return true;
        }
    }
    is_3d && (req.required_above.is_some() || req.required_below.is_some())
}

fn is_exact_match<T: Copy>(
    cand: &AutoTileCandidate<T>,
    req: &CellRequirement,
    mode: AutoTileMode,
    is_hex: bool,
    is_3d: bool,
) -> bool {
    for slot in 0..PEERING_SLOTS_4_SIDED {
        if is_slot_active(mode, is_hex, slot) && cand.peering[slot] != req.required_peering[slot] {
            return false;
        }
    }
    if is_3d && (cand.above != req.required_above || cand.below != req.required_below) {
        return false;
    }
    true
}

fn score_candidate<T: Copy>(
    cand: &AutoTileCandidate<T>,
    req: &CellRequirement,
    set_def: &AutoTileSet,
    is_hex: bool,
    is_3d: bool,
    skip_match_counts: bool,
) -> (bool, u8, u8, u8, bool) {
    let mode = set_def.mode;
    let mut exact = true;
    let mut side_vertical_matches = 0_u8;
    let mut corner_matches = 0_u8;
    let mut fallback_matches = 0_u8;

    for slot in 0..PEERING_SLOTS_4_SIDED {
        if !is_slot_active(mode, is_hex, slot) {
            continue;
        }
        if cand.peering[slot] == req.required_peering[slot] {
            if !skip_match_counts {
                if is_side_slot(mode, is_hex, slot) {
                    side_vertical_matches += 1;
                } else if is_corner_slot(mode, is_hex, slot) {
                    corner_matches += 1;
                }
            }
        } else {
            exact = false;
            if cand.peering[slot] == req.fallback_peering[slot] {
                fallback_matches += 1;
            }
        }
    }

    if is_3d {
        if cand.above == req.required_above {
            if !skip_match_counts {
                side_vertical_matches += 1;
            }
        } else {
            exact = false;
            if cand.above == req.fallback_above {
                fallback_matches += 1;
            }
        }
        if cand.below == req.required_below {
            if !skip_match_counts {
                side_vertical_matches += 1;
            }
        } else {
            exact = false;
            if cand.below == req.fallback_below {
                fallback_matches += 1;
            }
        }
    }

    let untransformed_bonus = set_def.transforms.prefer_untransformed && cand.is_identity;
    (
        exact,
        side_vertical_matches,
        corner_matches,
        fallback_matches,
        untransformed_bonus,
    )
}

#[cfg(test)]
#[path = "tests/auto_tile_solver.rs"]
mod tests;
