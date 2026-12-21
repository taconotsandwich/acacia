use super::*;
use acacia_ui_api::UICollectionFieldId;
use acacia_ui_core::node_document::{UIBindingKind, UIItemSource, UITableColumnDef, UITableDef};

const FIELD_ATTRIBUTE: &str = "acacia-field";
const SORTABLE_ATTRIBUTE: &str = "acacia-sortable";

impl DocumentBuilder<'_> {
    pub(super) fn record_table(&mut self, view: Uuid, range: UISourceRange) {
        let Some(template_idx) = self
            .collection_views
            .iter()
            .find(|known| known.element == view)
            .map(|known| known.template)
        else {
            self.error(
                range,
                UICompileErrorKind::InvalidTable {
                    reason: "table requires a collection and row template".to_owned(),
                },
            );
            return;
        };
        let header = match self.table_header_row(view) {
            Ok(header) => header,
            Err(reason) => {
                self.error(range, UICompileErrorKind::InvalidTable { reason });
                return;
            }
        };
        if let Err(reason) = self.table_columns(template_idx, header).map(|columns| {
            self.tables.push(UITableDef { view, header, columns });
        }) {
            self.error(range, UICompileErrorKind::InvalidTable { reason });
        }
    }

    fn table_header_row(&self, view: Uuid) -> Result<Uuid, String> {
        let table = self.table_element(view, "table")?;
        let mut headers = Vec::new();
        for child_id in self.table_children(table) {
            if self.table_element(child_id, "thead").is_ok() {
                headers.push(child_id);
            } else if let Ok(colgroup) = self.table_element(child_id, "colgroup")
                && self
                    .table_children(colgroup)
                    .iter()
                    .all(|&col| self.table_element(col, "col").is_ok())
            {
                continue;
            } else if let Ok(tbody) = self.table_element(child_id, "tbody")
                && self.table_children(tbody).is_empty()
            {
                continue;
            } else {
                return Err("virtual table expects <thead> and optional <colgroup> or empty <tbody>".to_owned());
            }
        }
        let [thead_id] = headers.as_slice() else {
            return Err("virtual table requires one <thead>".to_owned());
        };
        let thead = self.table_element(*thead_id, "thead")?;
        let thead_rows = self.table_children(thead);
        let [header_id] = thead_rows.as_slice() else {
            return Err("<thead> must contain one header <tr>".to_owned());
        };
        let _ = self.table_element(*header_id, "tr")?;
        Ok(*header_id)
    }

    fn table_columns(&mut self, template_idx: u32, header: Uuid) -> Result<Vec<UITableColumnDef>, String> {
        let root = self.item_templates[template_idx as usize].root;
        let row = self.table_element(root, "tr")?;
        let header_node = self.table_element(header, "tr")?;
        let header_children = self.table_children(header_node);
        let row_children = self.table_children(row);
        if header_children.is_empty() || header_children.len() != row_children.len() {
            return Err("every column requires exactly one matching cell".to_owned());
        }
        let mut explicit_names: Vec<String> = Vec::new();
        let mut used_names: Vec<String> = Vec::new();
        let mut columns = Vec::new();
        for (col_idx, (&th_id, &td_id)) in header_children.iter().zip(&row_children).enumerate() {
            let th_node = self.table_element(th_id, "th")?;
            let th_name = th_node.attribute("name").map(str::to_owned);
            let field_name = th_node
                .attribute(FIELD_ATTRIBUTE)
                .filter(|name| is_authoring_identity(name))
                .ok_or("column requires an acacia-field read by its row template")?
                .to_owned();
            let sortable_attr = th_node.attribute(SORTABLE_ATTRIBUTE).map(str::to_owned);

            let td_node = self.table_element(td_id, "td")?;
            let td_name = td_node.attribute("name").map(str::to_owned);

            if let Some(name) = &th_name {
                if !is_authoring_identity(name) {
                    return Err("column requires a valid name".to_owned());
                }
                if explicit_names.iter().any(|known| known == name) {
                    return Err(format!("column '{name}' is declared twice"));
                }
                match &td_name {
                    Some(cell_name) if cell_name != name => {
                        return Err(format!("column '{name}' requires one matching td"));
                    }
                    None if row_children.iter().enumerate().any(|(other_idx, &other)| {
                        other_idx != col_idx
                            && self
                                .table_element(other, "td")
                                .is_ok_and(|cell| cell.attribute("name") == Some(name.as_str()))
                    }) =>
                    {
                        return Err("table cells must follow authored column order".to_owned());
                    }
                    _ => {}
                }
                explicit_names.push(name.clone());
            }

            let field = UICollectionFieldId::from_name(&field_name);
            if !self
                .item_bindings
                .iter()
                .any(|binding| binding.template == template_idx && binding.source == UIItemSource::Field(field))
            {
                return Err("column field is not read by its row template".to_owned());
            }
            let sortable = match sortable_attr.as_deref() {
                None | Some("false") => false,
                Some("" | "true") => true,
                Some(_) => return Err("acacia-sortable must be true or false".to_owned()),
            };
            if sortable
                && !self.collection_fields.iter().any(|known| {
                    known.id == field
                        && matches!(
                            known.kind,
                            UIBindingKind::Text
                                | UIBindingKind::Number
                                | UIBindingKind::Integer
                                | UIBindingKind::Boolean
                        )
                })
            {
                return Err("sortable column requires a scalar field".to_owned());
            }

            let name = unique_column_name(
                th_name.as_deref().or(td_name.as_deref()),
                &field_name,
                col_idx,
                &used_names,
            );
            used_names.push(name.clone());
            columns.push(UITableColumnDef {
                name,
                header: th_id,
                cell: td_id,
                field,
                sortable,
            });
        }
        Ok(columns)
    }

    fn table_children(&self, element: &UIElementNode) -> Vec<Uuid> {
        element
            .children
            .iter()
            .copied()
            .filter(|id| !matches!(&self.node(*id).kind, UINodeKind::Text(text) if text.trim().is_empty()))
            .collect()
    }

    fn table_element(&self, id: Uuid, tag: &str) -> Result<&UIElementNode, String> {
        match &self.node(id).kind {
            UINodeKind::Element(node) if node.tag == tag => Ok(node),
            _ => Err(format!("expected <{tag}>")),
        }
    }
}

fn unique_column_name(explicit: Option<&str>, field_name: &str, col_idx: usize, used: &[String]) -> String {
    let base = explicit.unwrap_or(field_name);
    if !used.iter().any(|known| known == base) {
        return base.to_owned();
    }
    let mut suffix = col_idx;
    loop {
        let candidate = format!("{field_name}-{suffix}");
        if !used.iter().any(|known| known == &candidate) {
            return candidate;
        }
        suffix += 1;
    }
}
