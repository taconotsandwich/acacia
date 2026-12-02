use super::{compile, document};
use acacia_ui_core::compiled::{CompiledUiDocument, table::CompiledColumnWidth};

const ROW: &str = concat!(
    r#"<template name="row"><tr data-item-key="$key">"#,
    r#"<td name="label" data-bind-text="$item.label"></td></tr></template>"#,
);

fn table(column: &str) -> String {
    document(
        ROW,
        &format!(
            "<table data-items=\"rows\" data-item-template=\"row\" item-height=\"20\">\
             <thead><tr>{column}</tr></thead></table>"
        ),
    )
}

#[test]
fn table_columns_compile_into_validated_header_and_cell_descriptors() {
    let compiled = compile(&table(
        r#"<th name="label" field="label" column-width="2fr" sortable>Label</th>"#,
    ))
    .unwrap();
    let table = &compiled.tables()[0];
    assert_eq!(table.columns[0].width, CompiledColumnWidth::Fraction(2.0));
    assert!(table.columns[0].sortable);
    assert_eq!(
        compiled.node(table.columns[0].header).unwrap().parent,
        Some(table.header)
    );
    assert_eq!(CompiledUiDocument::from_bytes(&compiled.to_bytes()).unwrap(), compiled);
}

#[test]
fn table_columns_match_positionally_without_name_attributes() {
    let compiled = compile(&document(
        r#"<template name="row"><tr data-item-key="$key">
            <td data-bind-text="$item.label"></td>
            <td data-bind-text="$item.status"></td>
        </tr></template>"#,
        r#"<table data-items="rows" data-item-template="row" item-height="20"><thead><tr>
            <th field="label" column-width="120" sortable>Label</th>
            <th field="status" column-width="1fr">Status</th>
        </tr></thead></table>"#,
    ))
    .unwrap();
    let columns = &compiled.tables()[0].columns;
    assert_eq!(columns.len(), 2);
    assert_eq!(columns[0].width, CompiledColumnWidth::Fixed(120.0));
    assert!(columns[0].sortable);
    assert_eq!(columns[1].width, CompiledColumnWidth::Fraction(1.0));
    assert!(!columns[1].sortable);
    assert_eq!(CompiledUiDocument::from_bytes(&compiled.to_bytes()).unwrap(), compiled);
}

#[test]
fn table_rejects_missing_cells_unknown_fields_and_invalid_widths() {
    for column in [
        r#"<th name="missing" field="label">Label</th>"#,
        r#"<th name="label" field="unknown">Label</th>"#,
        r#"<th name="label" field="label" column-width="0fr">Label</th>"#,
        r#"<th name="label" field="label" column-width="NaN">Label</th>"#,
        r#"<th name="label" field="label" sortable="maybe">Label</th>"#,
        r#"<div>Label</div>"#,
        "",
    ] {
        assert!(compile(&table(column)).is_err(), "{column}");
    }
}

#[test]
fn formatted_table_columns_ignore_only_whitespace_and_keep_cell_order() {
    let markup = |separator: &str, names: [&str; 2]| {
        let row = format!(
            r#"<template name="row"><tr data-item-key="$key">
                <td name="{}" data-bind-text="$item.label"></td>{separator}
                <td name="{}" data-bind-text="$item.label"></td>
            </tr></template>"#,
            names[0], names[1],
        );
        document(
            &row,
            &format!(
                r#"<table data-items="rows" data-item-template="row" item-height="20"><thead><tr>
                    <th name="first" field="label">First</th>{separator}
                    <th name="second" field="label">Second</th>
                </tr></thead></table>"#
            ),
        )
    };
    for separator in [" ", "\n  "] {
        let compiled = compile(&markup(separator, ["first", "second"])).unwrap();
        let columns = &compiled.tables()[0].columns;
        assert_eq!(columns.len(), 2);
        for (column, name) in columns.iter().zip(["first", "second"]) {
            assert_eq!(compiled.string(column.name), name);
        }
        assert!(compile(&markup(separator, ["second", "first"])).is_err());
    }
    assert!(compile(&markup("unexpected", ["first", "second"])).is_err());
}
