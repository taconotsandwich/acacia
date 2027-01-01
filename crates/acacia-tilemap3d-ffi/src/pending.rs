//! The calling script's pending cell writes during deferred dispatch, so
//! `acacia_tilemap3d_get_tile` reads them back before they flush.

use acacia_core::engine::ToScript;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use acacia_core::{BoundsInt, Entity};
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};
use acacia_tilemap3d::TileCell3D;
use glam::IVec3;

const CELLS: &str = "acacia.tilemap3d.cells";

/// A queued edit that sets many cells at once.
#[derive(Debug, Clone, Copy)]
enum Edit {
    Fill(BoundsInt, TileCell3D),
    ClearAll,
    Resize(BoundsInt),
}

impl Edit {
    /// The value this edit leaves at `cell`, or `None` when it leaves the
    /// cell alone.
    fn value(self, cell: IVec3) -> Option<TileCell3D> {
        match self {
            Self::Fill(area, tile) => area.contains(cell.to_script()).then_some(tile),
            Self::ClearAll => Some(TileCell3D::EMPTY),
            Self::Resize(bounds) => (!bounds.contains(cell.to_script())).then_some(TileCell3D::EMPTY),
        }
    }
}

/// Single-cell writes newer than every edit, and the edits in queue order.
#[derive(Debug, Default)]
struct Pending {
    cells: HashMap<IVec3, TileCell3D>,
    edits: Vec<Edit>,
}

type Shared = Rc<RefCell<Pending>>;

fn shared(entity: Entity) -> Shared {
    overlay_get_value::<Shared>(entity, CELLS).unwrap_or_else(|| {
        let pending = Shared::default();
        overlay_record_value(entity, CELLS, pending.clone());
        pending
    })
}

fn record_edit(entity: Entity, edit: Edit) {
    let pending = shared(entity);
    let mut pending = pending.borrow_mut();
    pending.cells.retain(|&cell, _| edit.value(cell).is_none());
    pending.edits.push(edit);
}

pub(super) fn record_tile(entity: Entity, cell: IVec3, tile: TileCell3D) {
    shared(entity).borrow_mut().cells.insert(cell, tile);
}

pub(super) fn record_fill(entity: Entity, area: BoundsInt, tile: TileCell3D) {
    record_edit(entity, Edit::Fill(area, tile));
}

pub(super) fn record_clear_all(entity: Entity) {
    record_edit(entity, Edit::ClearAll);
}

pub(super) fn record_resize(entity: Entity, bounds: BoundsInt) {
    record_edit(entity, Edit::Resize(bounds));
}

/// The value the calling script's pending writes leave at `cell`, or
/// `None` when none of them touches it.
pub(super) fn pending_tile(entity: Entity, cell: IVec3) -> Option<TileCell3D> {
    let pending = overlay_get_value::<Shared>(entity, CELLS)?;
    let pending = pending.borrow();
    pending
        .cells
        .get(&cell)
        .copied()
        .or_else(|| pending.edits.iter().rev().find_map(|edit| edit.value(cell)))
}
