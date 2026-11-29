use acacia_editor::presentation::hierarchy::HierarchyRow;
use std::collections::HashSet;

pub fn selected_ui_structure_row(
    outline: &[crate::ui_document::UiDocumentOutlineRow],
    requested_asset_id: &str,
    asset_id: &str,
    requested_element_id: &str,
) -> String {
    if requested_asset_id == asset_id && outline.iter().any(|row| row.id == requested_element_id) {
        return requested_element_id.to_string();
    }
    String::new()
}

pub fn flatten_ui_structure(
    outline: &[crate::ui_document::UiDocumentOutlineRow],
    selected_element_id: &str,
    collapsed: &HashSet<String>,
    filter: &str,
) -> Vec<HierarchyRow> {
    let filter = filter.trim().to_lowercase();
    let mut rows = Vec::new();

    if !filter.is_empty() {
        for outline_row in outline {
            if !ui_document_outline_matches(outline_row, filter.as_str()) {
                continue;
            }
            let row_index = rows.len() as i32;
            rows.push(ui_structure_row(
                outline_row,
                selected_element_id,
                0,
                true,
                row_index,
            ));
        }
        return rows;
    }

    let mut hidden_depth: Option<i32> = None;
    for outline_row in outline {
        if hidden_depth.is_some_and(|depth| outline_row.depth > depth) {
            continue;
        }
        if hidden_depth.is_some_and(|depth| outline_row.depth <= depth) {
            hidden_depth = None;
        }

        let expanded = !collapsed.contains(&outline_row.id);
        let row_index = rows.len() as i32;
        rows.push(ui_structure_row(
            outline_row,
            selected_element_id,
            outline_row.depth,
            expanded,
            row_index,
        ));
        if outline_row.has_children && !expanded {
            hidden_depth = Some(outline_row.depth);
        }
    }
    rows
}

fn ui_document_outline_matches(
    row: &crate::ui_document::UiDocumentOutlineRow,
    filter: &str,
) -> bool {
    row.label.to_lowercase().contains(filter)
        || row.text.to_lowercase().contains(filter)
        || row.tag.to_lowercase().contains(filter)
        || row.classes.to_lowercase().contains(filter)
}

fn ui_structure_row(
    outline: &crate::ui_document::UiDocumentOutlineRow,
    selected_element_id: &str,
    depth: i32,
    expanded: bool,
    index: i32,
) -> HierarchyRow {
    HierarchyRow {
        id: String::from(outline.id.as_str()),
        name: String::from(outline.label.as_str()),
        depth,
        selected: outline.id == selected_element_id,
        index,
        has_children: outline.has_children,
        expanded,
        active: true,
        script_count: 0,
        issue_count: 0,
        issue_tooltip: String::new(),
        // Not a world node; the row-icon glyph is world-hierarchy-only (falls
        // back to the generic document glyph).
        icon_token: String::new(),
    }
}
