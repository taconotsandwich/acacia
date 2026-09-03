//! The check every compiled document passes before it exists.

use acacia_ui_api::UiBindingId;

use crate::compiled::component::CompiledInstanceId;
use crate::compiled::error::CompiledUiDocumentError;
use crate::compiled::node::{CompiledNodeId, CompiledNodeKind};
use crate::compiled::strings::{CompiledStringId, CompiledStrings};
use crate::compiled::CompiledUiDocumentParts;

type Checked = Result<(), CompiledUiDocumentError>;

/// Prove `parts` describes a document: every index resolves, the tree is a
/// tree, and every table agrees with the nodes it points at.
pub(crate) fn validate(parts: &CompiledUiDocumentParts) -> Checked {
    if parts.nodes.is_empty() {
        return Err(CompiledUiDocumentError::EmptyDocument);
    }
    let checker = Checker { parts };
    checker.instances()?;
    checker.root()?;
    checker.nodes()?;
    checker.reachability()?;
    checker.local_ids()?;
    checker.text_slots()?;
    checker.bindings()?;
    checker.packages()?;
    checker.styles()?;
    checker.source()
}

struct Checker<'a> {
    parts: &'a CompiledUiDocumentParts,
}

impl Checker<'_> {
    fn strings(&self) -> &CompiledStrings {
        &self.parts.strings
    }

    fn string(&self, id: CompiledStringId) -> Checked {
        if self.strings().contains(id) {
            return Ok(());
        }
        Err(CompiledUiDocumentError::StringOutOfRange { id: id.index() })
    }

    fn node(&self, id: CompiledNodeId) -> Checked {
        if (id.index() as usize) < self.parts.nodes.len() {
            return Ok(());
        }
        Err(CompiledUiDocumentError::NodeOutOfRange { id: id.index() })
    }

    fn element(&self, id: CompiledNodeId) -> Checked {
        self.node(id)?;
        match self.parts.nodes[id.index() as usize].kind {
            CompiledNodeKind::Element(_) => Ok(()),
            CompiledNodeKind::Text(_) => {
                Err(CompiledUiDocumentError::NotAnElement { node: id.index() })
            }
        }
    }

    fn instance(&self, id: CompiledInstanceId) -> Checked {
        if (id.index() as usize) < self.parts.instances.len() {
            return Ok(());
        }
        Err(CompiledUiDocumentError::InstanceOutOfRange { id: id.index() })
    }

    /// Every instance nests inside an earlier one, so a projection path is
    /// finite without anyone walking it to find out.
    fn instances(&self) -> Checked {
        for (index, instance) in self.parts.instances.iter().enumerate() {
            self.string(instance.component)?;
            let Some(parent) = instance.parent else {
                continue;
            };
            self.instance(parent)?;
            if parent.index() as usize >= index {
                return Err(CompiledUiDocumentError::InstanceNotNested { id: index as u32 });
            }
        }
        Ok(())
    }

    fn root(&self) -> Checked {
        let root = self.parts.root;
        self.node(root)?;
        let node = &self.parts.nodes[root.index() as usize];
        if node.parent.is_some() {
            return Err(CompiledUiDocumentError::RootHasParent { node: root.index() });
        }
        if !matches!(node.kind, CompiledNodeKind::Element(_)) {
            return Err(CompiledUiDocumentError::RootNotAnElement { node: root.index() });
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
                        if self.parts.nodes[child.index() as usize].parent != Some(id) {
                            return Err(CompiledUiDocumentError::ParentMismatch {
                                node: child.index(),
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Every node hangs off the root exactly once.
    fn reachability(&self) -> Checked {
        let mut visited = vec![false; self.parts.nodes.len()];
        let mut stack = vec![self.parts.root];
        while let Some(id) = stack.pop() {
            let slot = &mut visited[id.index() as usize];
            if *slot {
                return Err(CompiledUiDocumentError::ParentMismatch { node: id.index() });
            }
            *slot = true;
            if let CompiledNodeKind::Element(element) = &self.parts.nodes[id.index() as usize].kind
            {
                stack.extend(element.children.iter().copied());
            }
        }
        match visited.iter().position(|seen| !seen) {
            Some(index) => Err(CompiledUiDocumentError::UnreachableNode { node: index as u32 }),
            None => Ok(()),
        }
    }

    /// One identity names one element in one scope.
    ///
    /// The scope is the element's component instance, so a body expanded twice
    /// declares its identities twice, once in each expansion. Only a name
    /// repeated inside a single scope leaves an element no one can address.
    fn local_ids(&self) -> Checked {
        let mut seen: Vec<(CompiledStringId, Option<CompiledInstanceId>)> =
            Vec::with_capacity(self.parts.local_ids.len());
        for local_id in &self.parts.local_ids {
            self.string(local_id.name)?;
            self.element(local_id.element)?;
            let scope = self.parts.nodes[local_id.element.index() as usize].instance;
            if seen.contains(&(local_id.name, scope)) {
                let name = self
                    .strings()
                    .get(local_id.name)
                    .unwrap_or_default()
                    .to_owned();
                return Err(CompiledUiDocumentError::DuplicateLocalId { name });
            }
            seen.push((local_id.name, scope));
        }
        Ok(())
    }

    fn text_slots(&self) -> Checked {
        let mut seen: Vec<CompiledNodeId> = Vec::with_capacity(self.parts.text_slots.len());
        for slot in &self.parts.text_slots {
            self.element(slot.element)?;
            if seen.contains(&slot.element) {
                return Err(CompiledUiDocumentError::DuplicateTextSlot {
                    element: slot.element.index(),
                });
            }
            seen.push(slot.element);
            let Some(text) = slot.text else {
                continue;
            };
            self.node(text)?;
            let is_text_child = matches!(
                self.parts.nodes[text.index() as usize].kind,
                CompiledNodeKind::Text(_)
            ) && self.parts.nodes[text.index() as usize].parent
                == Some(slot.element);
            if !is_text_child {
                return Err(CompiledUiDocumentError::TextSlotNotAChild {
                    element: slot.element.index(),
                    text: text.index(),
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
        let mut seen: Vec<UiBindingId> = Vec::with_capacity(self.parts.binding_slots.len());
        for slot in &self.parts.binding_slots {
            self.string(slot.name)?;
            let name = self.strings().get(slot.name).unwrap_or_default();
            if name.is_empty() || slot.id != UiBindingId::from_name(name) {
                return Err(CompiledUiDocumentError::BindingSlotNotDerived {
                    name: name.to_owned(),
                });
            }
            if seen.contains(&slot.id) {
                return Err(CompiledUiDocumentError::DuplicateBindingSlot {
                    name: name.to_owned(),
                });
            }
            seen.push(slot.id);
        }
        for binding in &self.parts.bindings {
            self.element(binding.element)?;
            if binding.slot as usize >= self.parts.binding_slots.len() {
                return Err(CompiledUiDocumentError::BindingSlotOutOfRange {
                    index: binding.slot,
                });
            }
        }
        Ok(())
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
                return Err(CompiledUiDocumentError::PackageOutOfRange {
                    index: element.package,
                });
            }
        }
        Ok(())
    }

    fn styles(&self) -> Checked {
        for rule in &self.parts.rules {
            self.string(rule.selector)?;
            if let Some(condition) = rule.condition {
                self.string(condition)?;
            }
            for container in &rule.containers {
                self.string(*container)?;
            }
        }
        for keyframes in &self.parts.keyframes {
            self.string(keyframes.name)?;
        }
        for link in &self.parts.stylesheet_links {
            self.string(*link)?;
        }
        Ok(())
    }

    fn source(&self) -> Checked {
        self.string(self.parts.source.document)?;
        if self.parts.source.lines.len() != self.parts.nodes.len() {
            return Err(CompiledUiDocumentError::SourceLineCountMismatch {
                nodes: self.parts.nodes.len(),
                lines: self.parts.source.lines.len(),
            });
        }
        Ok(())
    }
}
