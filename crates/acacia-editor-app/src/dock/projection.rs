use slint::{Model, ModelRc, VecModel};

use super::model::{DropPosition, Side};
use super::solve::SplitterLayout;
use crate::SplitterSlot;

/// Push `rows` into a persistent [`VecModel`] without ever swapping the model
/// handle: update each row in place when the length is unchanged (so bound
/// delegates survive -- keyboard focus included), and only replace the inner
/// vector wholesale when the length differs. The `ModelRc` the bridge holds is
/// never recreated, so the inspector and dock surfaces keep focus across the
/// common same-length refresh.
pub(crate) fn replace_model_rows<T: Clone + PartialEq + 'static>(
    model: &VecModel<T>,
    rows: Vec<T>,
) {
    if model.row_count() == rows.len() {
        for (index, row) in rows.into_iter().enumerate() {
            if model.row_data(index).as_ref() != Some(&row) {
                model.set_row_data(index, row);
            }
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

pub(crate) fn persistent_model<T: Clone + PartialEq + 'static>(
    current: ModelRc<T>,
    rows: Vec<T>,
) -> ModelRc<T> {
    if let Some(model) = current.as_any().downcast_ref::<VecModel<T>>() {
        replace_model_rows(model, rows);
        current
    } else {
        ModelRc::new(VecModel::from(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::{persistent_model, zone_to_int};
    use slint::{Model, ModelRc, VecModel};

    #[test]
    fn floating_menu_subscription_survives_dock_model_refresh_and_resize() {
        let initial = crate::WindowMenuEntry {
            id: "inspector".into(),
            title: "Inspector".into(),
            open: true,
            closable: true,
        };
        let model = ModelRc::new(VecModel::from(vec![initial.clone()]));
        let floating_menu = model.clone();
        let closed = crate::WindowMenuEntry {
            open: false,
            ..initial.clone()
        };
        let model = persistent_model(model, vec![closed]);
        assert!(!floating_menu.row_data(0).unwrap().open);
        let model = persistent_model(model, vec![initial.clone(), initial]);
        assert_eq!(floating_menu.row_count(), 2);
        assert!(floating_menu.row_data(0).unwrap().open);
        assert_eq!(model.row_count(), floating_menu.row_count());
    }

    #[test]
    fn zone_int_encoding_round_trips_every_variant() {
        use crate::dock::model::{DropPosition, Side};
        assert_eq!(zone_to_int(DropPosition::Center), 0);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Left)), 1);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Right)), 2);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Top)), 3);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Bottom)), 4);
    }
}
