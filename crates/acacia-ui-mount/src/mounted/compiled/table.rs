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

pub fn tables(
    document: &UINodeDocument,
    mounted: &HashMap<Uuid, Entity>,
    item_templates: &[super::UIItemTemplate],
) -> Vec<UITable> {
    document
        .tables
        .iter()
        .map(|table| {
            let view = document
                .collection_views
                .iter()
                .find(|view| view.element == table.view)
                .expect("validated table");
            let template = &item_templates[view.template as usize];
            UITable {
                view: *mounted.get(&table.view).expect("mounted table"),
                header: *mounted.get(&table.header).expect("mounted header"),
                columns: table
                    .columns
                    .iter()
                    .map(|column| UITableColumn {
                        header: *mounted.get(&column.header).expect("mounted column"),
                        cell: template
                            .node_ids
                            .iter()
                            .position(|&id| id == column.cell)
                            .expect("template cell") as u32,
                        field: column.field,
                        sortable: column.sortable,
                    })
                    .collect(),
            }
        })
        .collect()
}
