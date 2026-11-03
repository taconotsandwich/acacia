//! The ordered-list control: a header row with the count and an add button, then
//! element rows with move and remove buttons. A panel names its buttons
//! `<prefix>add`, `up`, `down` and `remove` and commits the operation through its
//! own transaction.

use acacia_editor::{
    presentation::inspector::{ArrayActions, component_array_op_from},
    state::ComponentArrayOp,
};
use acacia_ui::script::UiCollectionRow;

/// The operation a list button asks of the element at `index`, -1 on the header.
pub(crate) fn operation(button: &str, index: i32) -> Option<ComponentArrayOp> {
    let operation = match button {
        "add" => "insert",
        "up" => "move-up",
        "down" => "move-down",
        "remove" => "remove",
        _ => return None,
    };
    component_array_op_from(operation, index)
}

/// Binds the list controls of one row. `header` marks the list's own row and
/// `element` a row its element buttons may show on.
pub(crate) fn row(
    row: UiCollectionRow,
    name: &str,
    header: bool,
    element: bool,
    actions: &ArrayActions,
) -> UiCollectionRow {
    row.flag("array-add", header)
        .text(
            "array-count",
            if header {
                actions.count_label.as_str()
            } else {
                ""
            },
        )
        .text("array-add-tooltip", format!("Add {name} element"))
        .flag("array-element", element && actions.structure)
        .flag("array-up", actions.move_up)
}
