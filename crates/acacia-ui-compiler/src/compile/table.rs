use super::*;
use acacia_ui_api::UiCollectionFieldId;
use acacia_ui_core::compiled::table::{CompiledColumnWidth, CompiledTable, CompiledTableColumn};

impl DocumentBuilder<'_> {
    pub(super) fn compile_table_header(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        table: CompiledNodeId,
        range: UiSourceRange,
    ) -> CompiledNodeId {
        let tag = self.strings.intern("table-header");
        let header = self.push(
            CompiledNode {
                parent: Some(table),
                instance: self.expansion.instance,
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag,
                    dom_id: None,
                    local_id: None,
                    classes: Vec::new(),
                    attributes: Vec::new(),
                    inline_style: Vec::new(),
                    on_events: 0,
                    stop_events: 0,
                    children: Vec::new(),
                }),
            },
            range,
        );
        let children = self.compile_children(source, index, header);
        if let CompiledNodeKind::Element(node) = &mut self.nodes[header.index() as usize].kind {
            node.children = children;
        }
        header
    }

    pub(super) fn record_table(
        &mut self,
        view: CompiledNodeId,
        header: CompiledNodeId,
        range: UiSourceRange,
    ) {
        if let Err(reason) = self.table_columns(view, header).map(|columns| {
            self.tables.push(CompiledTable {
                view,
                header,
                columns,
            });
        }) {
            self.error(range, UiCompileErrorKind::InvalidTable { reason });
        }
    }

    fn table_columns(
        &self,
        view: CompiledNodeId,
        header: CompiledNodeId,
    ) -> Result<Vec<CompiledTableColumn>, String> {
        let view = self
            .collection_views
            .iter()
            .find(|known| known.element == view)
            .ok_or("table-view requires a collection and row template")?;
        let root = self.item_templates[view.template as usize].root;
        let row = self.table_element(root, "table-row")?;
        let header = self.table_element(header, "table-header")?;
        let header_children = self.table_children(header);
        let row_children = self.table_children(row);
        if header_children.is_empty() || header_children.len() != row_children.len() {
            return Err("every column requires exactly one matching cell".to_owned());
        }
        let mut columns = Vec::new();
        for &id in &header_children {
            let node = self.table_element(id, "table-column")?;
            let name = self
                .table_attribute(node, "name")
                .filter(|name| is_authoring_identity(name))
                .ok_or("column requires a valid name")?;
            if columns
                .iter()
                .any(|column: &CompiledTableColumn| self.strings.get(column.name) == Some(name))
            {
                return Err(format!("column '{name}' is declared twice"));
            }
            let field = self
                .table_attribute(node, "field")
                .filter(|name| is_authoring_identity(name))
                .ok_or("column requires a field read by its row template")?;
            let field = UiCollectionFieldId::from_name(field);
            if !self.item_bindings.iter().any(|binding| {
                binding.template == view.template
                    && binding.source == acacia_ui_core::compiled::CompiledItemSource::Field(field)
            }) {
                return Err("column field is not read by its row template".to_owned());
            }
            let width = self.table_attribute(node, "column-width").unwrap_or("1fr");
            let width = match width.strip_suffix("fr") {
                Some(value) => value.parse().ok().map(CompiledColumnWidth::Fraction),
                None => width.parse().ok().map(CompiledColumnWidth::Fixed),
            }
            .filter(|width| width.is_valid())
            .ok_or("column-width requires a positive finite number or fraction")?;
            let cells: Vec<_> = row_children
                .iter()
                .filter(|&&child| {
                    self.table_element(child, "table-cell")
                        .is_ok_and(|cell| self.table_attribute(cell, "name") == Some(name))
                })
                .copied()
                .collect();
            if cells.len() != 1 {
                return Err(format!("column '{name}' requires one matching table-cell"));
            }
            if cells[0] != row_children[columns.len()] {
                return Err("table cells must follow authored column order".to_owned());
            }
            let name = node
                .attributes
                .iter()
                .find(|attribute| self.strings.get(attribute.name) == Some("name"))
                .unwrap()
                .value;
            let sortable = match self.table_attribute(node, "sortable") {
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
            columns.push(CompiledTableColumn {
                name,
                header: id,
                cell: cells[0],
                field,
                width,
                sortable,
            });
        }
        Ok(columns)
    }

    fn table_children(&self, element: &CompiledElement) -> Vec<CompiledNodeId> {
        element.children.iter().copied().filter(|id| {
            !matches!(&self.nodes[id.index() as usize].kind,
                CompiledNodeKind::Text(text) if self.strings.get(*text).is_some_and(|text| text.trim().is_empty()))
        }).collect()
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
