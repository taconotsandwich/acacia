use slint::{Model, VecModel};

use super::model::{DropPosition, Side};
use super::solve::SplitterLayout;
use crate::SplitterSlot;

/// Push `rows` into a persistent [`VecModel`] without ever swapping the model
/// handle: update each row in place when the length is unchanged (so bound
/// delegates survive -- keyboard focus included), and only replace the inner
/// vector wholesale when the length differs. The `ModelRc` the bridge holds is
/// never recreated, so the inspector and dock surfaces keep focus across the
/// common same-length refresh.
pub(crate) fn replace_model_rows<T: Clone + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() == rows.len() {
        for (index, row) in rows.into_iter().enumerate() {
            model.set_row_data(index, row);
        }
    } else {
        model.set_vec(rows);
    }
}

/// Encode a [`DropPosition`] as the bridge's `panel-drag-hovered-zone` int:
/// 0 = Center, 1 = Left, 2 = Right, 3 = Top, 4 = Bottom. (-1, written by the
/// caller, means "no leaf hovered".) Kept beside the drag handlers so the
/// encoding stays in one place; the Slint overlay decodes the same scheme.
pub(crate) fn zone_to_int(position: DropPosition) -> i32 {
    match position {
        DropPosition::Center => 0,
        DropPosition::Edge(Side::Left) => 1,
        DropPosition::Edge(Side::Right) => 2,
        DropPosition::Edge(Side::Top) => 3,
        DropPosition::Edge(Side::Bottom) => 4,
    }
}

pub(super) fn splitter_slot(sp: &SplitterLayout) -> SplitterSlot {
    SplitterSlot {
        x: sp.rect.x,
        y: sp.rect.y,
        w: sp.rect.w,
        h: sp.rect.h,
        vertical: sp.vertical,
    }
}
