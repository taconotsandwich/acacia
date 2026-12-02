use super::*;
use acacia_ui_api::UiCollectionFieldId;
use acacia_ui_core::compiled::table::{CompiledColumnWidth, CompiledTable, CompiledTableColumn};

impl DocumentBuilder<'_> {
    pub(super) fn record_table(&mut self, view: CompiledNodeId, range: UiSourceRange) {
        let Some(template_idx) = self
            .collection_views
            .iter()
            .find(|known| known.element == view)
            .map(|known| known.template)
        else {
            self.error(
                range,
                UiCompileErrorKind::InvalidTable {
                    reason: "table requires a collection and row template".to_owned(),
                },
            );
            return;
        };
        let header = match self.table_header_row(view) {
            Ok(header) => header,
            Err(reason) => {
                self.error(range, UiCompileErrorKind::InvalidTable { reason });
                return;
            }
        };
        if let Err(reason) = self.table_columns(template_idx, header).map(|columns| {
            self.tables.push(CompiledTable { view, header, columns });
        }) {
            self.error(range, UiCompileErrorKind::InvalidTable { reason });
        }
    }

    fn table_header_row(&self, view: CompiledNodeId) -> Result<CompiledNodeId, String> {
        let table = self.table_element(view, "table")?;
        let mut headers = Vec::new();
        for child_id in self.table_children(table) {
            if self.table_element(child_id, "thead").is_ok() {
                headers.push(child_id);
            } else if let Ok(tbody) = self.table_element(child_id, "tbody")
                && self.table_children(tbody).is_empty()
            {
                continue;
            } else {
                return Err("virtual table expects <thead> and optional empty <tbody>".to_owned());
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

    fn table_columns(&mut self, template_idx: u32, header: CompiledNodeId) -> Result<Vec<CompiledTableColumn>, String> {
        let root = self.item_templates[template_idx as usize].root;
        let row = self.table_element(root, "tr")?;
        let header_node = self.table_element(header, "tr")?;
        let header_children = self.table_children(header_node);
        let row_children = self.table_children(row);
        if header_children.is_empty() || header_children.len() != row_children.len() {
            return Err("every column requires exactly one matching cell".to_owned());
        }
        let mut explicit_names: Vec<String> = Vec::new();
        let mut used_ids: Vec<CompiledStringId> = Vec::new();
        let mut columns = Vec::new();
        for (col_idx, (&th_id, &td_id)) in header_children.iter().zip(&row_children).enumerate() {
            let th_node = self.table_element(th_id, "th")?;
            let th_name = self.table_attribute(th_node, "name").map(str::to_owned);
            let field_name = self
                .table_attribute(th_node, "field")
                .filter(|name| is_authoring_identity(name))
                .ok_or("column requires a field read by its row template")?
                .to_owned();
            let width_spec = self
                .table_attribute(th_node, "column-width")
                .unwrap_or("1fr")
                .to_owned();
            let sortable_attr = self.table_attribute(th_node, "sortable").map(str::to_owned);

            let td_node = self.table_element(td_id, "td")?;
            let td_name = self.table_attribute(td_node, "name").map(str::to_owned);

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
                                .is_ok_and(|cell| self.table_attribute(cell, "name") == Some(name.as_str()))
                    }) =>
                    {
                        return Err("table cells must follow authored column order".to_owned());
                    }
                    _ => {}
                }
                explicit_names.push(name.clone());
            }

            let field = UiCollectionFieldId::from_name(&field_name);
            if !self.item_bindings.iter().any(|binding| {
                binding.template == template_idx
                    && binding.source == acacia_ui_core::compiled::CompiledItemSource::Field(field)
            }) {
                return Err("column field is not read by its row template".to_owned());
            }
            let width = match width_spec.strip_suffix("fr") {
                Some(value) => value.parse().ok().map(CompiledColumnWidth::Fraction),
                None => width_spec.parse().ok().map(CompiledColumnWidth::Fixed),
            }
            .filter(|width| width.is_valid())
            .ok_or("column-width requires a positive finite number or fraction")?;

            let sortable = match sortable_attr.as_deref() {
                None | Some("false") => false,
                Some("" | "true") => true,
                Some(_) => return Err("sortable must be true or false".to_owned()),
            };
            if sortable
                && !self.collection_fields.iter().any(|known| {
                    known.id == field
                        && matches!(
                            known.kind,
                            acacia_ui_core::compiled::CompiledBindingKind::Text
                                | acacia_ui_core::compiled::CompiledBindingKind::Number
                                | acacia_ui_core::compiled::CompiledBindingKind::Integer
                                | acacia_ui_core::compiled::CompiledBindingKind::Boolean
                        )
                })
            {
                return Err("sortable column requires a scalar field".to_owned());
            }

            let name = self.unique_column_name(
                th_name.as_deref().or(td_name.as_deref()),
                &field_name,
                col_idx,
                &used_ids,
            );
            used_ids.push(name);
            columns.push(CompiledTableColumn {
                name,
                header: th_id,
                cell: td_id,
                field,
                width,
                sortable,
            });
        }
        Ok(columns)
    }

    fn unique_column_name(
        &mut self,
        explicit: Option<&str>,
        field_name: &str,
        col_idx: usize,
        used: &[CompiledStringId],
    ) -> CompiledStringId {
        let base = explicit.unwrap_or(field_name);
        let candidate = self.strings.intern(base);
        if !used.contains(&candidate) {
            return candidate;
        }
        let mut suffix = col_idx;
        loop {
            let id = self.strings.intern(&format!("{field_name}-{suffix}"));
            if !used.contains(&id) {
                return id;
            }
            suffix += 1;
        }
    }

    fn table_children(&self, element: &CompiledElement) -> Vec<CompiledNodeId> {
        element
            .children
            .iter()
            .copied()
            .filter(|id| {
                !matches!(&self.nodes[id.index() as usize].kind,
                CompiledNodeKind::Text(text) if self.strings.get(*text).is_some_and(|text| text.trim().is_empty()))
            })
            .collect()
    }

    fn table_element(&self, id: CompiledNodeId, tag: &str) -> Result<&CompiledElement, String> {
        match &self.nodes[id.index() as usize].kind {
            CompiledNodeKind::Element(node) if self.strings.get(node.tag) == Some(tag) => Ok(node),
            _ => Err(format!("expected <{tag}>")),
        }
    }

    fn table_attribute<'a>(&'a self, node: &CompiledElement, name: &str) -> Option<&'a str> {
        node.attributes
            .iter()
            .find(|attribute| self.strings.get(attribute.name) == Some(name))
            .and_then(|attribute| self.strings.get(attribute.value))
    }
}
