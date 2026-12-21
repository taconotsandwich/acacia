//! Validation every [`UINodeDocument`] passes on construction or decode.

use std::collections::{HashMap, HashSet};

use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId, UIPropertyId};
use uuid::Uuid;

use super::binding::{UIBindingKind, UIBindingSurface, UIBindingTarget, binding_attribute};
use super::collection::UIItemSource;
use super::error::UINodeDocumentError;
use super::{UINodeDocument, UINodeKind};

type Checked = Result<(), UINodeDocumentError>;

pub(crate) fn validate(doc: &UINodeDocument) -> Checked {
    if doc.nodes.is_empty() {
        return Err(UINodeDocumentError::EmptyDocument);
    }
    let mut index_by_id = HashMap::with_capacity(doc.nodes.len());
    for (idx, node) in doc.nodes.iter().enumerate() {
        if index_by_id.insert(node.id, idx).is_some() {
            return Err(UINodeDocumentError::DuplicateNodeId { node: node.id });
        }
    }
    let checker = Checker { doc, index_by_id };
    checker.instances()?;
    checker.root()?;
    checker.nodes()?;
    checker.reachability()?;
    checker.local_ids()?;
    checker.bindings()?;
    checker.collections()?;
    checker.tables()?;
    checker.packages()
}

struct Checker<'a> {
    doc: &'a UINodeDocument,
    index_by_id: HashMap<Uuid, usize>,
}

impl Checker<'_> {
    fn node_idx(&self, id: Uuid) -> Result<usize, UINodeDocumentError> {
        self.index_by_id
            .get(&id)
            .copied()
            .ok_or(UINodeDocumentError::UnknownNode { node: id })
    }

    fn element(&self, id: Uuid) -> Result<&super::UIElementNode, UINodeDocumentError> {
        let idx = self.node_idx(id)?;
        match &self.doc.nodes[idx].kind {
            UINodeKind::Element(element) => Ok(element),
            UINodeKind::Text(_) => Err(UINodeDocumentError::NotAnElement { node: id }),
        }
    }

    fn element_tag(&self, id: Uuid) -> Option<&str> {
        let idx = *self.index_by_id.get(&id)?;
        match &self.doc.nodes[idx].kind {
            UINodeKind::Element(element) => Some(element.tag.as_str()),
            UINodeKind::Text(_) => None,
        }
    }

    fn instances(&self) -> Checked {
        let mut seen: HashMap<Uuid, usize> = HashMap::with_capacity(self.doc.instances.len());
        for (index, instance) in self.doc.instances.iter().enumerate() {
            if let Some(parent) = instance.parent {
                let Some(&parent_idx) = seen.get(&parent) else {
                    if self.doc.instances.iter().any(|entry| entry.id == parent) {
                        return Err(UINodeDocumentError::InstanceNotNested { instance: instance.id });
                    }
                    return Err(UINodeDocumentError::UnknownInstance { instance: parent });
                };
                if parent_idx >= index {
                    return Err(UINodeDocumentError::InstanceNotNested { instance: instance.id });
                }
            }
            seen.insert(instance.id, index);
        }
        Ok(())
    }

    fn root(&self) -> Checked {
        let idx = self.node_idx(self.doc.root)?;
        let node = &self.doc.nodes[idx];
        if node.parent.is_some() {
            return Err(UINodeDocumentError::RootHasParent { node: self.doc.root });
        }
        if !matches!(node.kind, UINodeKind::Element(_)) {
            return Err(UINodeDocumentError::RootNotAnElement { node: self.doc.root });
        }
        Ok(())
    }

    fn nodes(&self) -> Checked {
        for node in &self.doc.nodes {
            if let Some(parent) = node.parent {
                self.node_idx(parent)?;
            }
            if let Some(instance) = &node.instance
                && !self
                    .doc
                    .instances
                    .iter()
                    .any(|entry| entry.id == instance.instance_root)
            {
                return Err(UINodeDocumentError::UnknownInstance {
                    instance: instance.instance_root,
                });
            }
            if let UINodeKind::Element(element) = &node.kind {
                for &child in &element.children {
                    let child_idx = self.node_idx(child)?;
                    if self.doc.nodes[child_idx].parent != Some(node.id) {
                        return Err(UINodeDocumentError::ParentMismatch { node: child });
                    }
                }
            }
        }
        Ok(())
    }

    fn reachability(&self) -> Checked {
        let mut visited = vec![false; self.doc.nodes.len()];
        let mut stack = vec![self.doc.root];
        for template in &self.doc.item_templates {
            self.node_idx(template.root)?;
            stack.push(template.root);
        }
        while let Some(id) = stack.pop() {
            let idx = self.node_idx(id)?;
            if visited[idx] {
                return Err(UINodeDocumentError::ParentMismatch { node: id });
            }
            visited[idx] = true;
            if let UINodeKind::Element(element) = &self.doc.nodes[idx].kind {
                stack.extend(element.children.iter().copied());
            }
        }
        if let Some(idx) = visited.iter().position(|seen| !seen) {
            return Err(UINodeDocumentError::UnreachableNode {
                node: self.doc.nodes[idx].id,
            });
        }
        Ok(())
    }

    fn tree_root(&self, mut id: Uuid) -> Uuid {
        while let Some(parent) = self.index_by_id.get(&id).and_then(|&idx| self.doc.nodes[idx].parent) {
            id = parent;
        }
        id
    }

    fn local_ids(&self) -> Checked {
        let mut seen: HashSet<(String, Option<Uuid>, Uuid)> = HashSet::new();
        for node in &self.doc.nodes {
            let UINodeKind::Element(element) = &node.kind else {
                continue;
            };
            let Some(name) = &element.local_id else {
                continue;
            };
            let scope = node.instance.as_ref().map(|inst| inst.instance_root);
            let root = self.tree_root(node.id);
            if !seen.insert((name.clone(), scope, root)) {
                return Err(UINodeDocumentError::DuplicateLocalId { name: name.clone() });
            }
        }
        Ok(())
    }

    fn bindings(&self) -> Checked {
        let mut seen: Vec<UIBindingId> = Vec::with_capacity(self.doc.binding_slots.len());
        for slot in &self.doc.binding_slots {
            if slot.name.is_empty() || slot.id != UIBindingId::from_name(&slot.name) {
                return Err(UINodeDocumentError::BindingSlotNotDerived {
                    name: slot.name.clone(),
                });
            }
            if seen.contains(&slot.id) {
                return Err(UINodeDocumentError::DuplicateBindingSlot {
                    name: slot.name.clone(),
                });
            }
            seen.push(slot.id);
        }
        for (position, binding) in self.doc.bindings.iter().enumerate() {
            self.element(binding.element)?;
            if binding.slot as usize >= self.doc.binding_slots.len() {
                return Err(UINodeDocumentError::BindingSlotOutOfRange { index: binding.slot });
            }
            let kind = self.binding_kind(binding.element, binding.target)?;
            if let UIBindingTarget::CustomProperty { .. } = binding.target
                && self.doc.bindings[..position]
                    .iter()
                    .any(|earlier| earlier.element == binding.element && earlier.target == binding.target)
            {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
            if kind != self.doc.binding_slots[binding.slot as usize].kind
                || (binding.inverted && kind != UIBindingKind::Boolean)
            {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
        }
        Ok(())
    }

    fn collections(&self) -> Checked {
        for template in &self.doc.item_templates {
            self.element(template.root)?;
            let idx = self.node_idx(template.root)?;
            if self.doc.nodes[idx].parent.is_some() {
                return Err(UINodeDocumentError::ItemTemplateRootHasParent { node: template.root });
            }
        }
        for (index, field) in self.doc.collection_fields.iter().enumerate() {
            if field.id != UICollectionFieldId::from_name(&field.name) {
                return Err(UINodeDocumentError::CollectionFieldNotDerived {
                    name: field.name.clone(),
                });
            }
            if self.doc.collection_fields[..index]
                .iter()
                .any(|earlier| earlier.id == field.id)
            {
                return Err(UINodeDocumentError::DuplicateCollectionField {
                    name: field.name.clone(),
                });
            }
        }
        for (position, binding) in self.doc.item_bindings.iter().enumerate() {
            self.template(binding.template)?;
            self.element(binding.element)?;
            let kind = self.binding_kind(binding.element, binding.target)?;
            if let UIBindingTarget::CustomProperty { .. } = binding.target
                && self.doc.item_bindings[..position].iter().any(|earlier| {
                    earlier.template == binding.template
                        && earlier.element == binding.element
                        && earlier.target == binding.target
                })
            {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
            if binding.inverted && kind != UIBindingKind::Boolean {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
            let supplied = match binding.source {
                UIItemSource::Field(id) => {
                    self.doc
                        .collection_fields
                        .iter()
                        .find(|field| field.id == id)
                        .ok_or(UINodeDocumentError::CollectionFieldOutOfRange { id: id.value() })?
                        .kind
                        == kind
                }
                source => source.supplies(kind),
            };
            if !supplied {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
        }
        for view in &self.doc.collection_views {
            self.element(view.element)?;
            self.template(view.template)?;
            if view.collection != UICollectionId::from_name(&view.name) {
                return Err(UINodeDocumentError::CollectionNotDerived {
                    name: view.name.clone(),
                });
            }
        }
        Ok(())
    }

    fn template(&self, index: u32) -> Checked {
        if (index as usize) < self.doc.item_templates.len() {
            return Ok(());
        }
        Err(UINodeDocumentError::ItemTemplateOutOfRange { index })
    }

    fn tables(&self) -> Checked {
        for (index, table) in self.doc.tables.iter().enumerate() {
            let invalid = || UINodeDocumentError::InvalidTable { node: table.view };
            self.element(table.view)?;
            self.element(table.header)?;
            let header_idx = self.node_idx(table.header)?;
            let thead = self.doc.nodes[header_idx].parent.ok_or_else(invalid)?;
            self.element(thead)?;
            let thead_idx = self.node_idx(thead)?;
            let view = self
                .doc
                .collection_views
                .iter()
                .find(|view| view.element == table.view)
                .ok_or_else(invalid)?;
            let root = self.doc.item_templates[view.template as usize].root;
            if table.columns.is_empty()
                || view.overscan.is_none()
                || self.element_tag(table.view) != Some("table")
                || self.doc.nodes[thead_idx].parent != Some(table.view)
                || self.element_tag(thead) != Some("thead")
                || self.element_tag(table.header) != Some("tr")
                || self.element_tag(root) != Some("tr")
                || self.doc.tables[..index]
                    .iter()
                    .any(|earlier| earlier.view == table.view)
            {
                return Err(invalid());
            }
            for (position, column) in table.columns.iter().enumerate() {
                self.element(column.header)?;
                self.element(column.cell)?;
                let col_header_idx = self.node_idx(column.header)?;
                let col_cell_idx = self.node_idx(column.cell)?;
                if self.doc.nodes[col_header_idx].parent != Some(table.header)
                    || self.element_tag(column.header) != Some("th")
                    || self.doc.nodes[col_cell_idx].parent != Some(root)
                    || self.element_tag(column.cell) != Some("td")
                    || !self.doc.collection_fields.iter().any(|field| field.id == column.field)
                    || table.columns[..position].iter().any(|earlier| {
                        earlier.name == column.name || earlier.header == column.header || earlier.cell == column.cell
                    })
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }

    fn packages(&self) -> Checked {
        for element in &self.doc.package_elements {
            self.element(element.element)?;
            if element.package as usize >= self.doc.packages.len() {
                return Err(UINodeDocumentError::PackageOutOfRange { index: element.package });
            }
        }
        Ok(())
    }

    fn invalid_binding(&self, node: Uuid, target: UIBindingTarget) -> UINodeDocumentError {
        let label = match target {
            UIBindingTarget::Property(property) => {
                binding_attribute(property).map_or_else(|| format!("property {}", property.value()), str::to_owned)
            }
            UIBindingTarget::CustomProperty { declaration } => self
                .element(node)
                .ok()
                .and_then(|element| {
                    element
                        .inline_declarations()
                        .get(declaration as usize)
                        .and_then(|decl| decl.value.custom_property())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| format!("style declaration {declaration}")),
        };
        UINodeDocumentError::InvalidBindingTarget { node, target: label }
    }

    fn binding_kind(&self, node: Uuid, target: UIBindingTarget) -> Result<UIBindingKind, UINodeDocumentError> {
        let element = self.element(node)?;
        match target {
            UIBindingTarget::CustomProperty { declaration } => {
                let decls = element.inline_declarations();
                let Some(name) = decls
                    .get(declaration as usize)
                    .and_then(|decl| decl.value.custom_property())
                else {
                    return Err(self.invalid_binding(node, target));
                };
                let matches = decls
                    .iter()
                    .filter(|decl| decl.value.custom_property() == Some(name))
                    .count();
                if matches != 1 {
                    return Err(self.invalid_binding(node, target));
                }
                Ok(UIBindingKind::Number)
            }
            UIBindingTarget::Property(property) => {
                let surface = UIBindingSurface {
                    tag: &element.tag,
                    input_type: element.attribute("type"),
                    selection_mode: acacia_ui_api::UISelectionMode::for_element(
                        &element.tag,
                        element.attribute(acacia_ui_api::SELECTION_MODE_ATTRIBUTE),
                        element.attribute("multiple"),
                    ),
                };
                let kind = surface
                    .kind_of(property)
                    .ok_or_else(|| self.invalid_binding(node, target))?;
                if property == UIPropertyId::TEXT && self.doc.text_slot(node).is_none() {
                    return Err(self.invalid_binding(node, target));
                }
                Ok(kind)
            }
        }
    }
}
