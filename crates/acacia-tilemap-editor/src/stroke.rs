use std::collections::BTreeSet;

use crate::brush::TilemapPaintMode;

/// Dimension-specific cell targeting and box bounds calculation for a stroke.
pub trait TilemapTargeting<C> {
    type Pointer;
    type Bounds: Clone + PartialEq + Eq;

    fn target(&self, pointer: &Self::Pointer, mode: TilemapPaintMode) -> Option<C>;
    fn bounds_from_corners(&self, origin: C, corner: C) -> Option<Self::Bounds>;
}

/// Captured cells or box region of one completed stroke, in deterministic order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TilemapStrokeSnapshot<C, B, T> {
    pub mode: TilemapPaintMode,
    pub tile_id: i32,
    pub auto_tile_set: i32,
    pub auto_tile_terrain: i32,
    pub transform: T,
    pub cells: BTreeSet<C>,
    pub box_bounds: Option<B>,
}

/// Active or last-committed preview of a stroke.
#[derive(Debug, PartialEq, Eq)]
pub struct TilemapStrokePreview<'a, C, B, T> {
    pub mode: TilemapPaintMode,
    pub tile_id: i32,
    pub transform: &'a T,
    pub cells: &'a BTreeSet<C>,
    pub box_bounds: Option<&'a B>,
    pub active: bool,
}

/// Generic tilemap stroke accumulator shared by 2D and 3D tools.
#[derive(Debug, Clone)]
pub struct TilemapStroke<C, B, T> {
    active: bool,
    mode: TilemapPaintMode,
    tile_id: i32,
    auto_tile_set: i32,
    auto_tile_terrain: i32,
    transform: Option<T>,
    cells: BTreeSet<C>,
    box_origin: Option<C>,
    box_corner: Option<C>,
    box_bounds: Option<B>,
    committed: Option<TilemapStrokeSnapshot<C, B, T>>,
}

impl<C, B, T> Default for TilemapStroke<C, B, T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C, B, T> TilemapStroke<C, B, T> {
    pub fn new() -> Self {
        Self {
            active: false,
            mode: TilemapPaintMode::Paint,
            tile_id: -1,
            auto_tile_set: -1,
            auto_tile_terrain: -1,
            transform: None,
            cells: BTreeSet::new(),
            box_origin: None,
            box_corner: None,
            box_bounds: None,
            committed: None,
        }
    }

    /// Resolves the effective mode for a pointer press: right-drag while in
    /// `Paint` mode erases without changing the brush mode.
    pub const fn effective_mode(brush_mode: TilemapPaintMode, secondary_button: bool) -> TilemapPaintMode {
        if secondary_button && matches!(brush_mode, TilemapPaintMode::Paint) {
            TilemapPaintMode::Erase
        } else {
            brush_mode
        }
    }

    pub const fn is_active(&self) -> bool {
        self.active
    }

    pub fn active_mode(&self) -> Option<TilemapPaintMode> {
        self.active.then_some(self.mode)
    }

    pub fn box_origin(&self) -> Option<&C> {
        self.box_origin.as_ref()
    }

    pub fn box_corner(&self) -> Option<&C> {
        self.box_corner.as_ref()
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.transform = None;
        self.cells.clear();
        self.box_origin = None;
        self.box_corner = None;
        self.box_bounds = None;
    }

    pub fn clear_committed_preview(&mut self) {
        self.committed = None;
    }

    pub fn preview(&self) -> Option<TilemapStrokePreview<'_, C, B, T>> {
        if self.active {
            let transform = self.transform.as_ref()?;
            return Some(TilemapStrokePreview {
                mode: self.mode,
                tile_id: self.tile_id,
                transform,
                cells: &self.cells,
                box_bounds: self.box_bounds.as_ref(),
                active: true,
            });
        }
        let committed = self.committed.as_ref()?;
        Some(TilemapStrokePreview {
            mode: committed.mode,
            tile_id: committed.tile_id,
            transform: &committed.transform,
            cells: &committed.cells,
            box_bounds: committed.box_bounds.as_ref(),
            active: false,
        })
    }
}

impl<C: Ord + Clone, B: Clone, T: Clone> TilemapStroke<C, B, T> {
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        &mut self,
        mode: TilemapPaintMode,
        tile_id: i32,
        auto_tile_set: i32,
        auto_tile_terrain: i32,
        transform: T,
        cell: C,
        initial_box: Option<B>,
    ) -> bool {
        if mode == TilemapPaintMode::Pick {
            return false;
        }
        if mode.is_box() && initial_box.is_none() {
            return false;
        }
        self.cancel();
        self.active = true;
        self.mode = mode;
        self.tile_id = if mode.is_erase() { -1 } else { tile_id };
        self.auto_tile_set = auto_tile_set;
        self.auto_tile_terrain = auto_tile_terrain;
        self.transform = Some(transform);
        if mode.is_box() {
            self.box_origin = Some(cell.clone());
            self.box_corner = Some(cell);
            self.box_bounds = initial_box;
        } else {
            self.cells.insert(cell);
        }
        true
    }

    pub fn drag_cell(&mut self, cell: C) {
        if self.active && !self.mode.is_box() {
            self.cells.insert(cell);
        }
    }

    pub fn drag_box(&mut self, corner: C, bounds: B) {
        if self.active && self.mode.is_box() {
            self.box_corner = Some(corner);
            self.box_bounds = Some(bounds);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_with_targeting<G: TilemapTargeting<C, Bounds = B>>(
        &mut self,
        targeting: &G,
        pointer: &G::Pointer,
        mode: TilemapPaintMode,
        tile_id: i32,
        auto_tile_set: i32,
        auto_tile_terrain: i32,
        transform: T,
    ) -> Option<C> {
        if mode == TilemapPaintMode::Pick {
            return None;
        }
        let cell = targeting.target(pointer, mode)?;
        let initial_box = if mode.is_box() {
            Some(targeting.bounds_from_corners(cell.clone(), cell.clone())?)
        } else {
            None
        };
        self.begin(
            mode,
            tile_id,
            auto_tile_set,
            auto_tile_terrain,
            transform,
            cell.clone(),
            initial_box,
        )
        .then_some(cell)
    }

    pub fn drag_with_targeting<G: TilemapTargeting<C, Bounds = B>>(
        &mut self,
        targeting: &G,
        pointer: &G::Pointer,
    ) -> Option<C> {
        if !self.active {
            return None;
        }
        let cell = targeting.target(pointer, self.mode)?;
        if self.mode.is_box() {
            let origin = self.box_origin.clone()?;
            let bounds = targeting.bounds_from_corners(origin, cell.clone())?;
            self.drag_box(cell.clone(), bounds);
        } else {
            self.drag_cell(cell.clone());
        }
        Some(cell)
    }

    pub fn finish(&mut self) -> Option<TilemapStrokeSnapshot<C, B, T>> {
        if !self.active || (self.cells.is_empty() && self.box_bounds.is_none()) {
            self.cancel();
            return None;
        }
        let transform = self.transform.take()?;
        let snapshot = TilemapStrokeSnapshot {
            mode: self.mode,
            tile_id: self.tile_id,
            auto_tile_set: self.auto_tile_set,
            auto_tile_terrain: self.auto_tile_terrain,
            transform,
            cells: std::mem::take(&mut self.cells),
            box_bounds: self.box_bounds.take(),
        };
        self.active = false;
        self.box_origin = None;
        self.box_corner = None;
        self.committed = Some(snapshot.clone());
        Some(snapshot)
    }
}

#[cfg(test)]
#[path = "tests/stroke.rs"]
mod tests;
