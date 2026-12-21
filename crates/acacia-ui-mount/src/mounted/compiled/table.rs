use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ui_api::UICollectionFieldId;
use acacia_ui_core::node_document::UINodeDocument;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct UITableColumn {
    pub header: Entity,
    /// Offset of the column's cell inside the row's item template prototype.
    pub cell: u32,
    pub field: UICollectionFieldId,
    pub sortable: bool,
}

#[derive(Clone, Debug)]
pub struct UITable {
    pub view: Entity,
    pub header: Entity,
    pub columns: Vec<UITableColumn>,
}

pub fn tables(document: &UINodeDocument, mounted: &HashMap<Uuid, Entity>) -> Vec<UITable> {
    document
        .tables
        .iter()
        .map(|table| {
            let view = document
                .collection_views
                .iter()
                .find(|view| view.element == table.view)
                .expect("validated table");
            let root = document.item_templates[view.template as usize].root;
            let mut cells: HashMap<Uuid, u32> = HashMap::new();
            super::push_node_subtree(document, root, None, &mut Vec::new(), &mut cells, None);
            UITable {
                view: *mounted.get(&table.view).expect("mounted table"),
                header: *mounted.get(&table.header).expect("mounted header"),
                columns: table
                    .columns
                    .iter()
                    .map(|column| UITableColumn {
                        header: *mounted.get(&column.header).expect("mounted column"),
                        cell: *cells.get(&column.cell).expect("template cell"),
                        field: column.field,
                        sortable: column.sortable,
                    })
                    .collect(),
            }
        })
        .collect()
}
