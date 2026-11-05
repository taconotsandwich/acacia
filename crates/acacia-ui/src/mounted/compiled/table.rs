use acacia_ui_api::UiCollectionFieldId;
use acacia_ui_core::compiled::{CompiledUiDocument, table::CompiledColumnWidth};

#[derive(Clone, Debug)]
pub(crate) struct UiTableColumn {
    pub header: u32,
    pub cell: u32,
    pub field: UiCollectionFieldId,
    pub width: CompiledColumnWidth,
    pub sortable: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct UiTable {
    pub view: u32,
    pub header: u32,
    pub columns: Vec<UiTableColumn>,
}

pub(super) fn tables(compiled: &CompiledUiDocument, mounted: &[Option<u32>]) -> Vec<UiTable> {
    compiled
        .tables()
        .iter()
        .map(|table| {
            let view = compiled
                .collection_views()
                .iter()
                .find(|view| view.element == table.view)
                .expect("validated table");
            let root = compiled.item_templates()[view.template as usize].root;
            let mut cells = vec![None; compiled.nodes().len()];
            super::push_compiled_node(compiled, root, None, &mut Vec::new(), &mut cells);
            UiTable {
                view: mounted[table.view.index() as usize].expect("mounted table"),
                header: mounted[table.header.index() as usize].expect("mounted header"),
                columns: table
                    .columns
                    .iter()
                    .map(|column| UiTableColumn {
                        header: mounted[column.header.index() as usize].expect("mounted column"),
                        cell: cells[column.cell.index() as usize].expect("template cell"),
                        field: column.field,
                        width: column.width,
                        sortable: column.sortable,
                    })
                    .collect(),
            }
        })
        .collect()
}
