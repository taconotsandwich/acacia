//! The check every compiled document passes before it exists.

use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId, UIPropertyId};

use crate::compiled::CompiledUIDocumentParts;
use crate::compiled::binding::{CompiledBindingKind, CompiledBindingSurface, CompiledBindingTarget, binding_attribute};
use crate::compiled::collection::CompiledItemSource;
use crate::compiled::component::CompiledInstanceId;
use crate::compiled::error::CompiledUIDocumentError;
use crate::compiled::node::{CompiledNodeId, CompiledNodeKind};
use crate::compiled::strings::{CompiledStringId, CompiledStrings};

type Checked = Result<(), CompiledUIDocumentError>;

/// Prove `parts` describes a document: every index resolves, the tree is a
/// tree, and every table agrees with the nodes it points at.
pub(crate) fn validate(parts: &CompiledUIDocumentParts) -> Checked {
    if parts.nodes.is_empty() {
        return Err(CompiledUIDocumentError::EmptyDocument);
    }
    let checker = Checker { parts };
    checker.instances()?;
    checker.root()?;
    checker.nodes()?;
    checker.reachability()?;
    checker.local_ids()?;
    checker.text_slots()?;
    checker.bindings()?;
    checker.collections()?;
    checker.tables()?;
    checker.packages()?;
    checker.styles()?;
    checker.source()
}

struct Checker<'a> {
    parts: &'a CompiledUIDocumentParts,
}

impl Checker<'_> {
    fn element_tag(&self, id: CompiledNodeId) -> Option<&str> {
        match &self.parts.nodes[id.value() as usize].kind {
            CompiledNodeKind::Element(element) => self.strings().get(element.tag),
            CompiledNodeKind::Text(_) => None,
        }
    }

    fn tables(&self) -> Checked {
        for (index, table) in self.parts.tables.iter().enumerate() {
            let invalid = || CompiledUIDocumentError::InvalidTable {
                node: table.view.value(),
            };
            self.element(table.view)?;
            self.element(table.header)?;
            let thead = self.parts.nodes[table.header.value() as usize]
                .parent
                .ok_or_else(invalid)?;
            self.element(thead)?;
            let view = self
                .parts
                .collection_views
                .iter()
                .find(|view| view.element == table.view)
                .ok_or_else(invalid)?;
            let root = self.parts.item_templates[view.template as usize].root;
            if table.columns.is_empty()
                || view.overscan.is_none()
                || self.element_tag(table.view) != Some("table")
                || self.parts.nodes[thead.value() as usize].parent != Some(table.view)
                || self.element_tag(thead) != Some("thead")
                || self.element_tag(table.header) != Some("tr")
                || self.element_tag(root) != Some("tr")
                || self.parts.tables[..index]
                    .iter()
                    .any(|earlier| earlier.view == table.view)
            {
                return Err(invalid());
            }
            for (position, column) in table.columns.iter().enumerate() {
                self.string(column.name)?;
                self.element(column.header)?;
                self.element(column.cell)?;
                if self.parts.nodes[column.header.value() as usize].parent != Some(table.header)
                    || self.element_tag(column.header) != Some("th")
                    || self.parts.nodes[column.cell.value() as usize].parent != Some(root)
                    || self.element_tag(column.cell) != Some("td")
                    || !self
                        .parts
                        .collection_fields
                        .iter()
                        .any(|field| field.id == column.field)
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
    fn strings(&self) -> &CompiledStrings {
        &self.parts.strings
    }

    fn string(&self, id: CompiledStringId) -> Checked {
        if self.strings().contains(id) {
            return Ok(());
        }
        Err(CompiledUIDocumentError::StringOutOfRange { id: id.value() })
    }

    fn node(&self, id: CompiledNodeId) -> Checked {
        if (id.value() as usize) < self.parts.nodes.len() {
            return Ok(());
        }
        Err(CompiledUIDocumentError::NodeOutOfRange { id: id.value() })
    }

    fn element(&self, id: CompiledNodeId) -> Checked {
        self.node(id)?;
        match self.parts.nodes[id.value() as usize].kind {
            CompiledNodeKind::Element(_) => Ok(()),
            CompiledNodeKind::Text(_) => Err(CompiledUIDocumentError::NotAnElement { node: id.value() }),
        }
    }

    fn instance(&self, id: CompiledInstanceId) -> Checked {
        if (id.value() as usize) < self.parts.instances.len() {
            return Ok(());
        }
        Err(CompiledUIDocumentError::InstanceOutOfRange { id: id.value() })
    }

    /// Every instance nests inside an earlier one, so a projection path is
    /// finite without anyone walking it to find out.
    fn instances(&self) -> Checked {
        for (index, instance) in self.parts.instances.iter().enumerate() {
            self.string(instance.component)?;
            self.string(instance.source.document)?;
            let Some(parent) = instance.parent else {
                continue;
            };
            self.instance(parent)?;
            if parent.value() as usize >= index {
                return Err(CompiledUIDocumentError::InstanceNotNested { id: index as u32 });
            }
        }
        Ok(())
    }

    fn root(&self) -> Checked {
        let root = self.parts.root;
        self.node(root)?;
        let node = &self.parts.nodes[root.value() as usize];
        if node.parent.is_some() {
            return Err(CompiledUIDocumentError::RootHasParent { node: root.value() });
        }
        if !matches!(node.kind, CompiledNodeKind::Element(_)) {
            return Err(CompiledUIDocumentError::RootNotAnElement { node: root.value() });
        }
        Ok(())
    }

    fn nodes(&self) -> Checked {
        for (index, node) in self.parts.nodes.iter().enumerate() {
            let id = CompiledNodeId::new(index as u32);
            if let Some(parent) = node.parent {
                self.node(parent)?;
            }
            if let Some(instance) = node.instance {
                self.instance(instance)?;
            }
            match &node.kind {
                CompiledNodeKind::Text(text) => self.string(*text)?,
                CompiledNodeKind::Element(element) => {
                    self.string(element.tag)?;
                    if let Some(dom_id) = element.dom_id {
                        self.string(dom_id)?;
                    }
                    if let Some(local_id) = element.local_id {
                        self.string(local_id)?;
                    }
                    for class in &element.classes {
                        self.string(*class)?;
                    }
                    for attribute in &element.attributes {
                        self.string(attribute.name)?;
                        self.string(attribute.value)?;
                    }
                    for child in &element.children {
                        self.node(*child)?;
                        if self.parts.nodes[child.value() as usize].parent != Some(id) {
                            return Err(CompiledUIDocumentError::ParentMismatch { node: child.value() });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Every node hangs off the root, or off one item template's root,
    /// exactly once.
    ///
    /// A template is a subgraph nothing in the document reaches: it is not a
    /// child of the element that projects it, because the element projects it
    /// once per record rather than holding it once. So a template root is a
    /// root here as much as the document's own is, and every node still has
    /// exactly one owner.
    fn reachability(&self) -> Checked {
        let mut visited = vec![false; self.parts.nodes.len()];
        let mut stack = vec![self.parts.root];
        for template in &self.parts.item_templates {
            self.node(template.root)?;
            stack.push(template.root);
        }
        while let Some(id) = stack.pop() {
            let slot = &mut visited[id.value() as usize];
            if *slot {
                return Err(CompiledUIDocumentError::ParentMismatch { node: id.value() });
            }
            *slot = true;
            if let CompiledNodeKind::Element(element) = &self.parts.nodes[id.value() as usize].kind {
                stack.extend(element.children.iter().copied());
            }
        }
        match visited.iter().position(|seen| !seen) {
            Some(index) => Err(CompiledUIDocumentError::UnreachableNode { node: index as u32 }),
            None => Ok(()),
        }
    }

    /// One identity names one element in one scope.
    ///
    /// The scope is the element's component instance, so a body expanded twice
    /// declares its identities twice, once in each expansion. Only a name
    /// repeated inside a single scope leaves an element no one can address.
    fn local_ids(&self) -> Checked {
        let mut seen: Vec<(CompiledStringId, Option<CompiledInstanceId>, CompiledNodeId)> =
            Vec::with_capacity(self.parts.local_ids.len());
        for local_id in &self.parts.local_ids {
            self.string(local_id.name)?;
            self.element(local_id.element)?;
            let scope = self.parts.nodes[local_id.element.value() as usize].instance;
            let root = self.tree_root(local_id.element);
            if seen.contains(&(local_id.name, scope, root)) {
                let name = self.strings().get(local_id.name).unwrap_or_default().to_owned();
                return Err(CompiledUIDocumentError::DuplicateLocalId { name });
            }
            seen.push((local_id.name, scope, root));
        }
        Ok(())
    }

    fn tree_root(&self, mut node: CompiledNodeId) -> CompiledNodeId {
        while let Some(parent) = self.parts.nodes[node.value() as usize].parent {
            node = parent;
        }
        node
    }

    /// Every collection table names something that exists, and every name in
    /// them is the identity it derives.
    fn collections(&self) -> Checked {
        for template in &self.parts.item_templates {
            self.string(template.name)?;
            self.element(template.root)?;
            if self.parts.nodes[template.root.value() as usize].parent.is_some() {
                return Err(CompiledUIDocumentError::ItemTemplateRootHasParent {
                    node: template.root.value(),
                });
            }
        }
        self.collection_fields()?;
        for (position, binding) in self.parts.item_bindings.iter().enumerate() {
            self.template(binding.template)?;
            self.element(binding.element)?;
            let kind = self.binding_kind(binding.element, binding.target)?;
            if let CompiledBindingTarget::CustomProperty { .. } = binding.target
                && self.parts.item_bindings[..position].iter().any(|earlier| {
                    earlier.template == binding.template
                        && earlier.element == binding.element
                        && earlier.target == binding.target
                })
            {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
            if binding.inverted && kind != CompiledBindingKind::Boolean {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
            let supplied = match binding.source {
                CompiledItemSource::Field(id) => {
                    self.parts
                        .collection_fields
                        .iter()
                        .find(|field| field.id == id)
                        .ok_or(CompiledUIDocumentError::CollectionFieldOutOfRange { id: id.value() })?
                        .kind
                        == kind
                }
                source => source.supplies(kind),
            };
            if !supplied {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
        }
        for view in &self.parts.collection_views {
            self.element(view.element)?;
            self.string(view.name)?;
            self.template(view.template)?;
            let name = self.strings().get(view.name).unwrap_or_default();
            if view.collection != UICollectionId::from_name(name) {
                return Err(CompiledUIDocumentError::CollectionNotDerived { name: name.to_owned() });
            }
        }
        Ok(())
    }

    /// One field name is one identity carrying one kind.
    fn collection_fields(&self) -> Checked {
        for (index, field) in self.parts.collection_fields.iter().enumerate() {
            self.string(field.name)?;
            let name = self.strings().get(field.name).unwrap_or_default();
            if field.id != UICollectionFieldId::from_name(name) {
                return Err(CompiledUIDocumentError::CollectionFieldNotDerived { name: name.to_owned() });
            }
            if self.parts.collection_fields[..index]
                .iter()
                .any(|earlier| earlier.id == field.id)
            {
                return Err(CompiledUIDocumentError::DuplicateCollectionField { name: name.to_owned() });
            }
        }
        Ok(())
    }

    fn template(&self, index: u32) -> Checked {
        if (index as usize) < self.parts.item_templates.len() {
            return Ok(());
        }
        Err(CompiledUIDocumentError::ItemTemplateOutOfRange { index })
    }

    fn text_slots(&self) -> Checked {
        let mut seen: Vec<CompiledNodeId> = Vec::with_capacity(self.parts.text_slots.len());
        for slot in &self.parts.text_slots {
            self.element(slot.element)?;
            if seen.contains(&slot.element) {
                return Err(CompiledUIDocumentError::DuplicateTextSlot {
                    element: slot.element.value(),
                });
            }
            seen.push(slot.element);
            let Some(text) = slot.text else {
                continue;
            };
            self.node(text)?;
            let is_text_child = matches!(self.parts.nodes[text.value() as usize].kind, CompiledNodeKind::Text(_))
                && self.parts.nodes[text.value() as usize].parent == Some(slot.element);
            if !is_text_child {
                return Err(CompiledUIDocumentError::TextSlotNotAChild {
                    element: slot.element.value(),
                    text: text.value(),
                });
            }
        }
        Ok(())
    }

    /// One name is one slot, and every binding draws from a slot the document
    /// declares.
    ///
    /// A slot's identity is derived from its name, so the check is that the
    /// table says what its own names say: a consumer that derives an identity
    /// from a name reaches the slot the compiler recorded, or nothing.
    fn bindings(&self) -> Checked {
        let mut seen: Vec<UIBindingId> = Vec::with_capacity(self.parts.binding_slots.len());
        for slot in &self.parts.binding_slots {
            self.string(slot.name)?;
            let name = self.strings().get(slot.name).unwrap_or_default();
            if name.is_empty() || slot.id != UIBindingId::from_name(name) {
                return Err(CompiledUIDocumentError::BindingSlotNotDerived { name: name.to_owned() });
            }
            if seen.contains(&slot.id) {
                return Err(CompiledUIDocumentError::DuplicateBindingSlot { name: name.to_owned() });
            }
            seen.push(slot.id);
        }
        for (position, binding) in self.parts.bindings.iter().enumerate() {
            self.element(binding.element)?;
            if binding.slot as usize >= self.parts.binding_slots.len() {
                return Err(CompiledUIDocumentError::BindingSlotOutOfRange { index: binding.slot });
            }
            let kind = self.binding_kind(binding.element, binding.target)?;
            if let CompiledBindingTarget::CustomProperty { .. } = binding.target
                && self.parts.bindings[..position]
                    .iter()
                    .any(|earlier| earlier.element == binding.element && earlier.target == binding.target)
            {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
            if kind != self.parts.binding_slots[binding.slot as usize].kind
                || (binding.inverted && kind != CompiledBindingKind::Boolean)
            {
                return Err(self.invalid_binding(binding.element, binding.target));
            }
        }
        Ok(())
    }

    fn invalid_binding(&self, node: CompiledNodeId, target: CompiledBindingTarget) -> CompiledUIDocumentError {
        let label = match target {
            CompiledBindingTarget::Property(property) => {
                // A property no binding may drive has no attribute to name it by.
                binding_attribute(property).map_or_else(|| format!("property {}", property.value()), str::to_owned)
            }
            CompiledBindingTarget::CustomProperty { declaration } => self
                .parts
                .nodes
                .get(node.value() as usize)
                .and_then(|entry| match &entry.kind {
                    CompiledNodeKind::Element(element) => element
                        .inline_style
                        .get(declaration as usize)
                        .and_then(|decl| decl.value.custom_property())
                        .map(str::to_owned),
                    CompiledNodeKind::Text(_) => None,
                })
                .unwrap_or_else(|| format!("style declaration {declaration}")),
        };
        CompiledUIDocumentError::InvalidBindingTarget {
            node: node.value(),
            target: label,
        }
    }

    fn binding_kind(
        &self,
        node: CompiledNodeId,
        target: CompiledBindingTarget,
    ) -> Result<CompiledBindingKind, CompiledUIDocumentError> {
        let CompiledNodeKind::Element(element) = &self.parts.nodes[node.value() as usize].kind else {
            return Err(CompiledUIDocumentError::NotAnElement { node: node.value() });
        };
        match target {
            CompiledBindingTarget::CustomProperty { declaration } => {
                let Some(name) = element
                    .inline_style
                    .get(declaration as usize)
                    .and_then(|decl| decl.value.custom_property())
                else {
                    return Err(self.invalid_binding(node, target));
                };
                let matches = element
                    .inline_style
                    .iter()
                    .filter(|decl| decl.value.custom_property() == Some(name))
                    .count();
                if matches != 1 {
                    return Err(self.invalid_binding(node, target));
                }
                Ok(CompiledBindingKind::Number)
            }
            CompiledBindingTarget::Property(property) => {
                let tag = self.strings().get(element.tag).unwrap_or_default();
                let attribute = |name| {
                    element
                        .attributes
                        .iter()
                        .find(|attribute| self.strings().get(attribute.name) == Some(name))
                        .and_then(|attribute| self.strings().get(attribute.value))
                };
                let surface = CompiledBindingSurface {
                    tag,
                    input_type: attribute("type"),
                    selection_mode: acacia_ui_api::UISelectionMode::for_element(
                        tag,
                        attribute(acacia_ui_api::SELECTION_MODE_ATTRIBUTE),
                        attribute("multiple"),
                    ),
                };
                let kind = surface
                    .kind_of(property)
                    .ok_or_else(|| self.invalid_binding(node, target))?;
                if property == UIPropertyId::TEXT && !self.parts.text_slots.iter().any(|slot| slot.element == node) {
                    return Err(self.invalid_binding(node, target));
                }
                Ok(kind)
            }
        }
    }

    fn packages(&self) -> Checked {
        for package in &self.parts.packages {
            self.string(package.owner)?;
            if let Some(extension) = package.runtime_extension {
                self.string(extension)?;
            }
        }
        for element in &self.parts.package_elements {
            self.element(element.element)?;
            if element.package as usize >= self.parts.packages.len() {
                return Err(CompiledUIDocumentError::PackageOutOfRange { index: element.package });
            }
        }
        Ok(())
    }

    fn styles(&self) -> Checked {
        for keyframes in &self.parts.keyframes {
            self.string(keyframes.name)?;
        }
        for face in &self.parts.font_faces {
            self.string(face.family)?;
            self.string(face.src)?;
        }
        let mut earlier = (0, 0, 0, 0);
        for (index, link) in self.parts.stylesheet_links.iter().enumerate() {
            self.string(link.href)?;
            let place = (link.rules, link.keyframes, link.font_faces, link.layers);
            if place.0 < earlier.0
                || place.1 < earlier.1
                || place.2 < earlier.2
                || place.3 < earlier.3
                || place.0 as usize > self.parts.rules.len()
                || place.1 as usize > self.parts.keyframes.len()
                || place.2 as usize > self.parts.font_faces.len()
                || place.3 as usize > self.parts.layer_order.len()
            {
                return Err(CompiledUIDocumentError::StylesheetLinkOutOfPlace { index: index as u32 });
            }
            earlier = place;
        }
        Ok(())
    }

    fn source(&self) -> Checked {
        self.string(self.parts.source.document)?;
        if self.parts.source.locations.len() != self.parts.nodes.len() {
            return Err(CompiledUIDocumentError::SourceLocationCountMismatch {
                nodes: self.parts.nodes.len(),
                locations: self.parts.source.locations.len(),
            });
        }
        for location in &self.parts.source.locations {
            self.string(location.document)?;
        }
        Ok(())
    }
}
