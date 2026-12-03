use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};

use super::*;
use crate::compiled::collection::CompiledListLayout;
use crate::compiled::table::{CompiledColumnWidth, CompiledTable, CompiledTableColumn};
use crate::compiled::{CompiledCollectionField, CompiledCollectionView, CompiledItemTemplate};

const TABLE: CompiledNodeId = CompiledNodeId::new(3);
const THEAD: CompiledNodeId = CompiledNodeId::new(4);
const HEADER: CompiledNodeId = CompiledNodeId::new(5);
const TITLE_TH: CompiledNodeId = CompiledNodeId::new(6);
const COUNT_TH: CompiledNodeId = CompiledNodeId::new(7);
const ROW: CompiledNodeId = CompiledNodeId::new(8);
const TITLE_TD: CompiledNodeId = CompiledNodeId::new(9);
const COUNT_TD: CompiledNodeId = CompiledNodeId::new(10);

/// The fixture with a two-column table beside the label: a header row of two
/// `th`, and a row template of two `td` that read the record's `title` and
/// `count`.
fn table_parts() -> CompiledUiDocumentParts {
    let (mut parts, named) = document_parts(&["table", "thead", "tr", "th", "td", "rows", "title", "count"]);
    let (table, thead, tr, th, td) = (named[0], named[1], named[2], named[3], named[4]);
    let (rows, title, count) = (named[5], named[6], named[7]);
    let node = |parent, tag, children| CompiledNode {
        parent,
        instance: None,
        kind: CompiledNodeKind::Element(element(tag, children)),
    };
    let CompiledNodeKind::Element(body) = &mut parts.nodes[0].kind else {
        unreachable!()
    };
    body.children.push(TABLE);
    parts.nodes.extend([
        node(Some(BODY), table, vec![THEAD]),
        node(Some(TABLE), thead, vec![HEADER]),
        node(Some(THEAD), tr, vec![TITLE_TH, COUNT_TH]),
        node(Some(HEADER), th, Vec::new()),
        node(Some(HEADER), th, Vec::new()),
        node(None, tr, vec![TITLE_TD, COUNT_TD]),
        node(Some(ROW), td, Vec::new()),
        node(Some(ROW), td, Vec::new()),
    ]);
    let location = parts.source.locations[0];
    parts.source.locations.resize(parts.nodes.len(), location);
    parts
        .item_templates
        .push(CompiledItemTemplate { name: rows, root: ROW });
    let field = |name, text, kind| CompiledCollectionField {
        id: UiCollectionFieldId::from_name(text),
        name,
        kind,
    };
    parts.collection_fields.extend([
        field(title, "title", CompiledBindingKind::Text),
        field(count, "count", CompiledBindingKind::Number),
    ]);
    parts.collection_views.push(CompiledCollectionView {
        element: TABLE,
        collection: UiCollectionId::from_name("rows"),
        name: rows,
        template: 0,
        layout: Some(CompiledListLayout::Fixed {
            height: 24.0,
            overscan: 2,
        }),
    });
    let column = |name, text, header, cell| CompiledTableColumn {
        name,
        header,
        cell,
        field: UiCollectionFieldId::from_name(text),
        width: CompiledColumnWidth::Fixed(120.0),
        sortable: true,
    };
    parts.tables.push(CompiledTable {
        view: TABLE,
        header: HEADER,
        columns: vec![
            column(title, "title", TITLE_TH, TITLE_TD),
            column(count, "count", COUNT_TH, COUNT_TD),
        ],
    });
    parts
}

fn invalid_table() -> CompiledUiDocumentError {
    CompiledUiDocumentError::InvalidTable { node: TABLE.index() }
}

fn tag_of(parts: &CompiledUiDocumentParts, node: CompiledNodeId) -> CompiledStringId {
    match &parts.nodes[node.index() as usize].kind {
        CompiledNodeKind::Element(element) => element.tag,
        CompiledNodeKind::Text(_) => unreachable!("the fixture's table nodes are elements"),
    }
}

#[test]
fn a_table_whose_header_and_rows_agree_is_a_document() {
    let document = CompiledUiDocument::new(table_parts()).expect("the table agrees with its nodes");
    assert_eq!(document.tables().len(), 1);
    assert_eq!(document.tables()[0].columns.len(), 2);
    assert_eq!(
        document.collection_views()[0].layout.map(CompiledListLayout::estimate),
        Some(24.0)
    );
    let decoded = CompiledUiDocument::from_bytes(&document.to_bytes()).expect("the bytes decode");
    assert_eq!(decoded, document);
}

#[test]
fn a_table_needs_columns_and_a_row_layout() {
    let mut no_columns = table_parts();
    no_columns.tables[0].columns.clear();
    assert_eq!(error(no_columns), invalid_table());

    let mut no_layout = table_parts();
    no_layout.collection_views[0].layout = None;
    assert_eq!(error(no_layout), invalid_table());
}

#[test]
fn a_column_needs_a_finite_positive_width() {
    for width in [
        CompiledColumnWidth::Fixed(0.0),
        CompiledColumnWidth::Fraction(-1.0),
        CompiledColumnWidth::Fraction(f32::INFINITY),
    ] {
        let mut parts = table_parts();
        parts.tables[0].columns[0].width = width;
        assert_eq!(error(parts), invalid_table(), "{width:?}");
    }
    assert!(CompiledColumnWidth::Fraction(1.0).is_valid());
}

#[test]
fn a_column_header_is_a_th_and_its_cell_a_td() {
    let mut header_cell = table_parts();
    let td = tag_of(&header_cell, TITLE_TD);
    let CompiledNodeKind::Element(header) = &mut header_cell.nodes[TITLE_TH.index() as usize].kind else {
        unreachable!()
    };
    header.tag = td;
    assert_eq!(error(header_cell), invalid_table());

    let mut row_header = table_parts();
    let th = tag_of(&row_header, TITLE_TH);
    let CompiledNodeKind::Element(cell) = &mut row_header.nodes[TITLE_TD.index() as usize].kind else {
        unreachable!()
    };
    cell.tag = th;
    assert_eq!(error(row_header), invalid_table());
}

#[test]
fn a_column_reads_a_field_the_document_declares() {
    let mut parts = table_parts();
    parts.tables[0].columns[0].field = UiCollectionFieldId::from_name("subtitle");
    assert_eq!(error(parts), invalid_table());
}

#[test]
fn two_columns_share_no_name_header_or_cell() {
    let mut same_name = table_parts();
    same_name.tables[0].columns[1].name = same_name.tables[0].columns[0].name;
    assert_eq!(error(same_name), invalid_table());

    let mut same_header = table_parts();
    same_header.tables[0].columns[1].header = TITLE_TH;
    assert_eq!(error(same_header), invalid_table());

    let mut same_cell = table_parts();
    same_cell.tables[0].columns[1].cell = TITLE_TD;
    assert_eq!(error(same_cell), invalid_table());
}

#[test]
fn a_row_layout_measures_from_its_height_or_estimate() {
    let fixed = CompiledListLayout::Fixed {
        height: 24.0,
        overscan: 3,
    };
    let variable = CompiledListLayout::Variable {
        estimate: 18.0,
        overscan: 1,
    };
    assert_eq!(fixed.estimate(), 24.0);
    assert_eq!(variable.estimate(), 18.0);
    assert_eq!(fixed.overscan(), 3);
    assert!(fixed.is_valid());
}
