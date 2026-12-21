use acacia_core::Entity;
use acacia_ui_api::UICollectionFieldId;
use acacia_ui_core::compiled::CompiledUIDocument;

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

pub fn tables(compiled: &CompiledUIDocument, mounted: &[Option<Entity>]) -> Vec<UITable> {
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
            super::push_compiled_node(compiled, root, None, &mut Vec::new(), &mut cells, None);
            UITable {
                view: mounted[table.view.value() as usize].expect("mounted table"),
                header: mounted[table.header.value() as usize].expect("mounted header"),
                columns: table
                    .columns
                    .iter()
                    .map(|column| UITableColumn {
                        header: mounted[column.header.value() as usize].expect("mounted column"),
                        cell: cells[column.cell.value() as usize].expect("template cell"),
                        field: column.field,
                        sortable: column.sortable,
                    })
                    .collect(),
            }
        })
        .collect()
}
