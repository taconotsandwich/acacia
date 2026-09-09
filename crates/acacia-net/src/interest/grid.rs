//! Uniform spatial grid for O(1) insert/remove and O(k) radius queries.
//!
//! The grid divides 3-D space into cubic cells of size `cell_size`. Each cell
//! holds an unordered list of `(Entity, Vec3)` pairs. Radius queries collect
//! all cells that overlap the query sphere, then filter to the exact radius.
//!
//! # Complexity
//!
//! For a uniform distribution of `n` entities in a play space of volume `V`:
//! - cell side = `s`, cell volume = `s^3`
//! - expected entities per cell: `n * s^3 / V`
//! - cells in a radius-`r` sphere: `~(2r/s + 1)^3`
//! - query cost: `O(k)` where `k` is the number of result entities, plus a
//!   constant proportional to the number of cells visited.
//!
//! Choose `cell_size` ≈ expected interaction radius for best throughput.

use std::collections::HashMap;

use acacia_core::Entity;
use glam::Vec3;

/// Integer 3-D cell coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CellKey(i32, i32, i32);

/// Entry stored per cell.
#[derive(Debug, Clone)]
struct GridEntry {
    entity: Entity,
    pos: Vec3,
}

/// Spatial grid.
///
/// All positions are in world-space units matching `Vec3`.
pub struct SpatialGrid {
    cell_size: f32,
    cells: HashMap<CellKey, Vec<GridEntry>>,
    /// Reverse index: entity -> cell key, for O(1) remove/update.
    entity_cell: HashMap<Entity, CellKey>,
}

impl SpatialGrid {
    pub fn contains(&self, entity: Entity) -> bool {
        self.entity_cell.contains_key(&entity)
    }

    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.entity_cell.keys().copied()
    }

    /// Construct with a uniform cubic cell size (in world units).
    ///
    /// A good default is the expected interest radius of a typical entity.
    pub fn new(cell_size: f32) -> Self {
        assert!(cell_size > 0.0, "cell_size must be positive");
        Self {
            cell_size,
            cells: HashMap::new(),
            entity_cell: HashMap::new(),
        }
    }

    fn key(&self, pos: Vec3) -> CellKey {
        CellKey(
            pos.x.div_euclid(self.cell_size).floor() as i32,
            pos.y.div_euclid(self.cell_size).floor() as i32,
            pos.z.div_euclid(self.cell_size).floor() as i32,
        )
    }

    /// Insert an entity at `pos`. Panics if the entity is already present.
    pub fn insert(&mut self, entity: Entity, pos: Vec3) {
        assert!(
            !self.entity_cell.contains_key(&entity),
            "entity already in grid; call move_entity instead"
        );
        let key = self.key(pos);
        self.entity_cell.insert(entity, key);
        self.cells
            .entry(key)
            .or_default()
            .push(GridEntry { entity, pos });
    }

    /// Remove an entity. Returns `true` if the entity was present.
    pub fn remove(&mut self, entity: Entity) -> bool {
        let Some(key) = self.entity_cell.remove(&entity) else {
            return false;
        };
        if let Some(cell) = self.cells.get_mut(&key) {
            cell.retain(|e| e.entity != entity);
            if cell.is_empty() {
                self.cells.remove(&key);
            }
        }
        true
    }

    /// Move an entity to a new position. No-op if `entity` is not in the grid.
    pub fn move_entity(&mut self, entity: Entity, new_pos: Vec3) {
        let Some(&old_key) = self.entity_cell.get(&entity) else {
            return;
        };
        let new_key = self.key(new_pos);
        if old_key == new_key {
            // Same cell: just update the position in-place.
            if let Some(cell) = self.cells.get_mut(&old_key) {
                for e in cell.iter_mut() {
                    if e.entity == entity {
                        e.pos = new_pos;
                        break;
                    }
                }
            }
        } else {
            // Different cell: remove from old, insert into new.
            if let Some(cell) = self.cells.get_mut(&old_key) {
                cell.retain(|e| e.entity != entity);
                if cell.is_empty() {
                    self.cells.remove(&old_key);
                }
            }
            self.entity_cell.insert(entity, new_key);
            self.cells.entry(new_key).or_default().push(GridEntry {
                entity,
                pos: new_pos,
            });
        }
    }

    /// Returns an iterator over all entities whose stored position is within
    /// `radius` of `center` (inclusive boundary, Euclidean distance).
    pub fn query_radius(&self, center: Vec3, radius: f32) -> impl Iterator<Item = Entity> + '_ {
        // Compute the range of cell keys that the bounding box of the sphere
        // covers, then filter to exact radius.
        let half = radius;
        let min_key = self.key(center - Vec3::splat(half));
        let max_key = self.key(center + Vec3::splat(half));

        let radius_sq = radius * radius;
        let cells = &self.cells;

        (min_key.0..=max_key.0)
            .flat_map(move |cx| {
                (min_key.1..=max_key.1)
                    .flat_map(move |cy| (min_key.2..=max_key.2).map(move |cz| CellKey(cx, cy, cz)))
            })
            .flat_map(move |key| cells.get(&key).into_iter().flat_map(|v| v.iter()))
            .filter(move |e| e.pos.distance_squared(center) <= radius_sq)
            .map(|e| e.entity)
    }

    /// Number of entities currently tracked.
    pub fn len(&self) -> usize {
        self.entity_cell.len()
    }

    /// True when the grid is empty.
    pub fn is_empty(&self) -> bool {
        self.entity_cell.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/interest/grid/mod.rs"]
mod tests;
