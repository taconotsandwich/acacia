use super::{compile, document, kinds};
use crate::diagnostic::UICompileErrorKind;
use acacia_ui_core::node_document::{UINodeDocument, UINodeKind};

const ROW: &str = concat!(
    r#"<template name="row"><tr acacia-item-key="$key" style="height: 20px">"#,
    r#"<td name="label" acacia-bind-text="$item.label"></td></tr></template>"#,
);

fn table(column: &str) -> String {
    document(
        ROW,
        &format!(
            "<table acacia-items=\"rows\" acacia-item-template=\"row\">\
             <thead><tr>{column}</tr></thead></table>"
        ),
    )
}

#[test]
fn table_columns_compile_into_validated_header_and_cell_descriptors() {
    let compiled = compile(&table(
        r#"<th name="label" acacia-field="label" style="width: 120px" acacia-sortable>Label</th>"#,
    ))
    .unwrap();
    let table = &compiled.tables[0];
    assert!(table.columns[0].sortable);
    assert_eq!(
        compiled.node(table.columns[0].header).unwrap().parent,
        Some(table.header)
    );
    assert_eq!(
        UINodeDocument::from_node_bytes(&compiled.to_node_bytes().unwrap())
            .unwrap()
            .1,
        compiled
    );
}

#[test]
fn table_columns_match_positionally_without_name_attributes() {
    let compiled = compile(&document(
        r#"<template name="row"><tr acacia-item-key="$key" style="height: 20px">
            <td acacia-bind-text="$item.label"></td>
            <td acacia-bind-text="$item.status"></td>
        </tr></template>"#,
        r#"<table acacia-items="rows" acacia-item-template="row">
            <colgroup><col style="width: 120px"><col></colgroup><thead><tr>
            <th acacia-field="label" acacia-sortable>Label</th>
            <th acacia-field="status">Status</th>
        </tr></thead></table>"#,
    ))
    .unwrap();
    let columns = &compiled.tables[0].columns;
    assert_eq!(columns.len(), 2);
    assert!(columns[0].sortable);
    assert!(!columns[1].sortable);
    assert_eq!(
        UINodeDocument::from_node_bytes(&compiled.to_node_bytes().unwrap())
            .unwrap()
            .1,
        compiled
    );
}

#[test]
fn table_rejects_missing_cells_unknown_fields_and_invalid_sortables() {
    for column in [
        r#"<th name="missing" acacia-field="label">Label</th>"#,
        r#"<th name="label" acacia-field="unknown">Label</th>"#,
        r#"<th name="label" acacia-field="label" column-width="120px">Label</th>"#, // legacy-rejected-in-test
        r#"<th name="label" acacia-field="label" acacia-sortable="maybe">Label</th>"#,
        r#"<div>Label</div>"#,
        "",
    ] {
        assert!(compile(&table(column)).is_err(), "{column}");
    }
}

#[test]
fn formatted_table_columns_keep_order_when_stray_text_is_foster_parented() {
    let markup = |separator: &str, names: [&str; 2]| {
        let row = format!(
            r#"<template name="row"><tr acacia-item-key="$key" style="height: 20px">
                <td name="{}" acacia-bind-text="$item.label"></td>{separator}
                <td name="{}" acacia-bind-text="$item.label"></td>
            </tr></template>"#,
            names[0], names[1],
        );
        document(
            &row,
            &format!(
                r#"<table acacia-items="rows" acacia-item-template="row"><thead><tr>
                    <th name="first" acacia-field="label">First</th>{separator}
                    <th name="second" acacia-field="label">Second</th>
                </tr></thead></table>"#
            ),
        )
    };
    for separator in [" ", "\n  "] {
        let compiled = compile(&markup(separator, ["first", "second"])).unwrap();
        let columns = &compiled.tables[0].columns;
        assert_eq!(columns.len(), 2);
        for (column, name) in columns.iter().zip(["first", "second"]) {
            assert_eq!(column.name, name);
        }
        assert!(compile(&markup(separator, ["second", "first"])).is_err());
    }
    let compiled = compile(&markup("unexpected", ["first", "second"])).unwrap();
    let children = super::body_children(&compiled);
    let [before, table] = children.as_slice() else {
        panic!("stray text is a sibling before the table");
    };
    let UINodeKind::Text(text) = &compiled.node(*before).unwrap().kind else {
        panic!("the first body child is the foster-parented text");
    };
    assert_eq!(text.trim(), "unexpected");
    assert_eq!(*table, compiled.tables[0].view);
}

#[test]
fn a_named_column_takes_an_unnamed_cell_unless_another_cell_carries_its_name() {
    let markup = |cells: &str| {
        document(
            &format!(r#"<template name="row"><tr acacia-item-key="$key" style="height: 20px">{cells}</tr></template>"#),
            concat!(
                r#"<table acacia-items="rows" acacia-item-template="row"><thead><tr>"#,
                r#"<th name="title" acacia-field="label">Label</th><th name="state" acacia-field="status">Status</th>"#,
                "</tr></thead></table>",
            ),
        )
    };

    let compiled = compile(&markup(
        r#"<td acacia-bind-text="$item.label"></td><td acacia-bind-text="$item.status"></td>"#,
    ))
    .expect("unnamed cells take the names of the columns above them");
    let names: Vec<&str> = compiled.tables[0]
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    assert_eq!(names, ["title", "state"]);

    let errors = compile(&markup(
        r#"<td acacia-bind-text="$item.label"></td><td name="title" acacia-bind-text="$item.status"></td>"#,
    ))
    .expect_err("the title cell stands under the state column");
    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::InvalidTable {
            reason: "table cells must follow authored column order".to_owned()
        }]
    );
}

#[test]
fn a_column_reading_a_field_its_row_template_never_reads_is_refused() {
    let errors = compile(&table(r#"<th name="label" acacia-field="status">Status</th>"#))
        .expect_err("the row template reads label, never status");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::InvalidTable {
            reason: "column field is not read by its row template".to_owned()
        }],
        "the template reading some other field does not make this one readable"
    );
}
