//! What a recorded [`EditorDomOp`] is certain to be refused for, judged on the
//! editor session thread by the rules the main thread writes by.

use acacia_editor_protocol::assets::validate_editor_image;
use acacia_editor_rs::native::{EditorDomOp, EditorElementImage};
use acacia_ui_api::UICommandError;
use acacia_ui_mount::UIDeclarations;
use acacia_ui_mount::dom::ops::{
    to_binding_value, to_binding_write, to_collection_change, to_collection_record, to_selection_key,
};
use acacia_ui_mount::presentation::check;

use super::apply::{to_draw_item, to_text_range};

/// Whether some document can take the values `op` carries.
pub(super) fn check_values(op: &EditorDomOp) -> Result<(), UICommandError> {
    match op {
        EditorDomOp::SetNumber { value, .. } => check::number(*value),
        EditorDomOp::SetValueAsNumber { value: Some(value), .. } => check::number(*value),
        EditorDomOp::SetSelectedIndex { index, .. } => check::selected_index(*index),
        EditorDomOp::SetSelectedKeys { keys, .. } => {
            check::selected_keys(&keys.iter().map(to_selection_key).collect::<Vec<_>>())
        }
        EditorDomOp::SetTextRanges { ranges, .. } => {
            let ranges: Vec<_> = ranges.iter().map(to_text_range).collect();
            check::text_ranges(ranges.iter().map(|(range, _)| range))
        }
        EditorDomOp::SetScrollOffset { offset, .. } => check::scroll_offset(*offset),
        EditorDomOp::ReplaceDrawList { items, .. } => {
            check::draw_items(&items.iter().map(to_draw_item).collect::<Vec<_>>())
        }
        EditorDomOp::SetImage {
            image: EditorElementImage::Rgba8 { width, height, pixels },
            ..
        } => validate_editor_image(*width, *height, pixels).map_err(|_| UICommandError::WrongValueKind),
        _ => Ok(()),
    }
}

/// Whether the names `op` writes to are ones `declarations` hold, with values
/// of the kinds they take.
pub(super) fn check_names(declarations: &UIDeclarations, op: &EditorDomOp) -> Result<(), UICommandError> {
    match op {
        EditorDomOp::SetBinding { binding, value, .. } => declarations
            .check_binding(*binding, &to_binding_value(value)?)
            .map(drop),
        EditorDomOp::ApplyBindings { writes, .. } => writes.iter().try_for_each(|write| {
            let write = to_binding_write(write)?;
            declarations.check_binding(write.binding, &write.value).map(drop)
        }),
        EditorDomOp::ReplaceCollection {
            collection, records, ..
        } => {
            let records = records
                .iter()
                .map(to_collection_record)
                .collect::<Result<Vec<_>, _>>()?;
            declarations.check_collection_records(*collection, &records)
        }
        EditorDomOp::ApplyCollectionDiff {
            collection, changes, ..
        } => {
            let changes = changes
                .iter()
                .map(to_collection_change)
                .collect::<Result<Vec<_>, _>>()?;
            declarations.check_collection_changes(*collection, &changes)
        }
        _ => Ok(()),
    }
}
