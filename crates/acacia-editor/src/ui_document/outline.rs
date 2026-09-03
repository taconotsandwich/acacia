//! The authored outline: what a document body holds, in source order.
//!
//! An outline row is authored fact read straight off the source tree — the
//! tag, the attributes as written, and the element's own text. Nothing here
//! interprets a value; the inspector and the cascade do that from the same
//! tree.

use acacia_ui_compiler::{authored_element_role, UiAuthoredElementRole, UiSourceDocument};

use super::{element_children, local_id, UiDocumentOutlineRow};

/// Every authored element under the document body, depth-first.
pub fn outline_rows(source: &UiSourceDocument) -> Vec<UiDocumentOutlineRow> {
    let mut rows = Vec::new();
    for child in element_children(source, source.body()) {
        push_row(source, child, 0, &mut rows);
    }
    rows
}

fn push_row(
    source: &UiSourceDocument,
    index: u32,
    depth: i32,
    rows: &mut Vec<UiDocumentOutlineRow>,
) {
    let Some(element) = source.node(index).and_then(|node| node.element()) else {
        return;
    };
    // An element that never takes an authoring identity is not a row, but what
    // it contains still is: the outline shows the author's elements, at the
    // depth their authored ancestors put them.
    if authored_element_role(&element.tag) == UiAuthoredElementRole::Document {
        for child in element_children(source, index) {
            push_row(source, child, depth, rows);
        }
        return;
    }

    let classes = source
        .attribute(index, "class")
        .unwrap_or_default()
        .to_owned();
    rows.push(UiDocumentOutlineRow {
        id: local_id(source, index).unwrap_or_default().to_owned(),
        tag: element.tag.clone(),
        label: label(&element.tag, &classes),
        depth,
        text: source
            .direct_text(index)
            .unwrap_or_default()
            .trim()
            .to_owned(),
        classes,
        inline_style: source
            .attribute(index, "style")
            .unwrap_or_default()
            .to_owned(),
        html_id: source.attribute(index, "id").unwrap_or_default().to_owned(),
        has_children: element_children(source, index).next().is_some(),
    });
    for child in element_children(source, index) {
        push_row(source, child, depth + 1, rows);
    }
}

fn label(tag: &str, classes: &str) -> String {
    if classes.is_empty() {
        tag.to_owned()
    } else {
        format!("{tag}.{}", classes.replace(' ', "."))
    }
}
