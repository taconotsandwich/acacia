use super::{compile, document};
use acacia_ui_core::compiled::{table::CompiledColumnWidth, CompiledUiDocument};

const ROW: &str = r#"<ui-template name="row"><table-row data-item-key="$key"><table-cell name="label" data-bind-text="$item.label"></table-cell></table-row></ui-template>"#;

fn table(column: &str) -> String {
    document(
        ROW,
        &format!(
            r#"<table-view data-items="rows" data-item-template="row" item-height="20">{column}</table-view>"#
        ),
    )
}

#[test]
fn table_columns_compile_into_validated_header_and_cell_descriptors() {
    let compiled = compile(&table(r#"<table-column name="label" field="label" column-width="2fr" sortable>Label</table-column>"#)).unwrap();
    let table = &compiled.tables()[0];
    assert_eq!(table.columns[0].width, CompiledColumnWidth::Fraction(2.0));
    assert!(table.columns[0].sortable);
    assert_eq!(
        compiled.node(table.columns[0].header).unwrap().parent,
        Some(table.header)
    );
    assert_eq!(
        CompiledUiDocument::from_bytes(&compiled.to_bytes()).unwrap(),
        compiled
    );
}

#[test]
fn table_rejects_missing_cells_unknown_fields_and_invalid_widths() {
    for column in [
        r#"<table-column name="missing" field="label">Label</table-column>"#,
        r#"<table-column name="label" field="unknown">Label</table-column>"#,
        r#"<table-column name="label" field="label" column-width="0fr">Label</table-column>"#,
        r#"<table-column name="label" field="label" column-width="NaN">Label</table-column>"#,
        r#"<table-column name="label" field="label" sortable="maybe">Label</table-column>"#,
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
            r#"<ui-template name="row"><table-row data-item-key="$key">
                <table-cell name="{}" data-bind-text="$item.label"></table-cell>{separator}
                <table-cell name="{}" data-bind-text="$item.label"></table-cell>
            </table-row></ui-template>"#,
            names[0], names[1],
        );
        document(
            &row,
            &format!(
                r#"<table-view data-items="rows" data-item-template="row" item-height="20">
                    <table-column name="first" field="label">First</table-column>{separator}
                    <table-column name="second" field="label">Second</table-column>
                </table-view>"#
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
