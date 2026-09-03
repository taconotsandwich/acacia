//! Compiling authored elements: identity, attributes, slots, and bindings.

use acacia_ui_api::{UiAuthoringEntry, UiAuthoringEntryKind, UiAuthoringObligation};
use acacia_ui_core::compiled::{
    writable_text_slot, CompiledAttribute, CompiledBinding, CompiledBindingTarget, CompiledElement,
    CompiledLocalId, CompiledNode, CompiledNodeId, CompiledNodeKind, CompiledPackageElement,
    CompiledPackageRequirement, CompiledStringId, CompiledTextSlot,
};

use crate::compile::component::{COMPONENT_TAG, FILL_TAG, SLOT_TAG, USE_TAG};
use crate::compile::DocumentBuilder;
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceDocument, UiSourceElement, UiSourceNodeKind};

/// The authored attribute that names an element inside its document.
const LOCAL_ID_ATTRIBUTE: &str = "data-acacia-id";

impl DocumentBuilder<'_> {
    /// Compile the node at `index` and everything under it.
    pub(crate) fn compile_node(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        parent: Option<CompiledNodeId>,
    ) -> Option<CompiledNodeId> {
        let node = source.node(index)?;
        match &node.kind {
            UiSourceNodeKind::Text(text) => Some(self.push_text(text, node.line, parent)),
            UiSourceNodeKind::Element(element) => {
                Some(self.push_element(source, index, element, node.line, parent))
            }
        }
    }

    fn push(&mut self, node: CompiledNode, line: u32) -> CompiledNodeId {
        let id = CompiledNodeId::new(self.nodes.len() as u32);
        self.nodes.push(node);
        self.lines.push(line);
        id
    }

    /// Compile one child, which may be a definition that compiles to nothing
    /// or an instance that compiles to a whole body.
    pub(crate) fn compile_child(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        parent: Option<CompiledNodeId>,
        siblings: &[u32],
        out: &mut Vec<CompiledNodeId>,
    ) {
        let Some(node) = source.node(index) else {
            return;
        };
        if let Some(element) = node.element() {
            match element.tag.as_str() {
                COMPONENT_TAG | FILL_TAG => return,
                USE_TAG => {
                    return self.expand_use(source, index, element, node.line, parent, out);
                }
                SLOT_TAG => {
                    return self.expand_slot(source, index, element, parent, out);
                }
                _ => {}
            }
        }
        if node.text().is_some_and(|text| text.trim().is_empty())
            && holds_elements(source, siblings)
        {
            return;
        }
        if let Some(child) = self.compile_node(source, index, parent) {
            out.push(child);
        }
    }

    fn push_text(
        &mut self,
        text: &str,
        line: u32,
        parent: Option<CompiledNodeId>,
    ) -> CompiledNodeId {
        let text = self.intern_substituted(text, line);
        let instance = self.expansion.instance;
        self.push(
            CompiledNode {
                parent,
                instance,
                kind: CompiledNodeKind::Text(text),
            },
            line,
        )
    }

    fn push_element(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        element: &UiSourceElement,
        line: u32,
        parent: Option<CompiledNodeId>,
    ) -> CompiledNodeId {
        let entry = self.declared_element(&element.tag, line);
        let tag = self.strings.intern(&element.tag);
        let instance = self.expansion.instance;
        let id = self.push(
            CompiledNode {
                parent,
                instance,
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag,
                    dom_id: None,
                    classes: Vec::new(),
                    local_id: None,
                    attributes: Vec::new(),
                    inline_style: Vec::new(),
                    children: Vec::new(),
                }),
            },
            line,
        );
        if let Some(entry) = entry {
            self.record_package_element(&entry, id);
        }

        let compiled = self.compile_attributes(element, index, id, line);
        let children = self.compile_children(source, index, id);
        let slot = text_slot(&children, &self.nodes);
        if let CompiledNodeKind::Element(node) = &mut self.nodes[id.index() as usize].kind {
            node.dom_id = compiled.dom_id;
            node.classes = compiled.classes;
            node.local_id = compiled.local_id;
            node.attributes = compiled.attributes;
            node.inline_style = compiled.inline_style;
            node.children = children;
        }
        if let Some(text) = slot {
            self.text_slots.push(CompiledTextSlot { element: id, text });
        }
        self.record_bindings(element, id, slot.is_some(), line);
        id
    }

    /// The manifest entry that declares `<tag>`, or an error naming it.
    fn declared_element(&mut self, tag: &str, line: u32) -> Option<UiAuthoringEntry> {
        let entry = self
            .manifest
            .entry(UiAuthoringEntryKind::Element, tag)
            .cloned();
        if entry.is_none() {
            self.error(
                line,
                UiCompileErrorKind::UnknownElement {
                    tag: tag.to_owned(),
                },
            );
        }
        entry
    }

    /// Record what an element owned by a package needs from the runtime.
    fn record_package_element(&mut self, entry: &UiAuthoringEntry, element: CompiledNodeId) {
        let UiAuthoringObligation::Package { owner, .. } = entry.obligation() else {
            return;
        };
        let Some(package) = self.manifest.package(owner) else {
            return;
        };
        let owner_id = self.strings.intern(owner.as_str());
        let index = match self
            .packages
            .iter()
            .position(|known| known.owner == owner_id)
        {
            Some(index) => index,
            None => {
                let runtime_extension = package
                    .runtime_extension()
                    .map(|key| self.strings.intern(key.as_str()));
                self.packages.push(CompiledPackageRequirement {
                    owner: owner_id,
                    schema_version: package.schema_version(),
                    runtime_extension,
                });
                self.packages.len() - 1
            }
        };
        self.package_elements.push(CompiledPackageElement {
            element,
            entry: entry.id(),
            package: index as u32,
        });
    }

    fn compile_attributes(
        &mut self,
        element: &UiSourceElement,
        index: u32,
        id: CompiledNodeId,
        line: u32,
    ) -> CompiledAttributes {
        let mut compiled = CompiledAttributes::default();
        for (name, value) in &element.attributes {
            let value = &self.substitute(value, line);
            match name.as_str() {
                "id" => compiled.dom_id = Some(self.strings.intern(value)),
                "class" => {
                    compiled.classes = value
                        .split_whitespace()
                        .map(|class| self.strings.intern(class))
                        .collect()
                }
                "style" => compiled.inline_style = self.compile_inline_style(value, line),
                LOCAL_ID_ATTRIBUTE => {
                    compiled.local_id = self.compile_local_id(value, index, id, line)
                }
                _ if CompiledBindingTarget::from_attribute(name).is_some() => {}
                _ => {
                    let name = self.strings.intern(name);
                    let value = self.strings.intern(value);
                    compiled.attributes.push(CompiledAttribute { name, value });
                }
            }
        }
        compiled
    }

    /// Check and record one authored `data-acacia-id`.
    ///
    /// An identity is recorded once per expansion, so the element it names is
    /// addressed inside the instance it stands in. The same authored element
    /// declaring it again in the next expansion is that same identity; a
    /// second authored element claiming the name is a duplicate wherever it
    /// stands, because a definition and the document that uses it are one
    /// source file and the editor addresses an identity by the element that
    /// carries it.
    fn compile_local_id(
        &mut self,
        value: &str,
        index: u32,
        element: CompiledNodeId,
        line: u32,
    ) -> Option<CompiledStringId> {
        if value.is_empty() {
            self.error(line, UiCompileErrorKind::EmptyLocalId);
            return None;
        }
        if !is_authoring_identity(value) {
            self.error(
                line,
                UiCompileErrorKind::InvalidLocalId {
                    value: value.to_owned(),
                },
            );
            return None;
        }
        let name = self.strings.intern(value);
        let declared = self
            .declared_ids
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, declarer)| *declarer);
        match declared {
            Some(declarer) if declarer != index => {
                self.error(
                    line,
                    UiCompileErrorKind::DuplicateLocalId {
                        value: value.to_owned(),
                    },
                );
                return None;
            }
            Some(_) => {}
            None => self.declared_ids.push((name, index)),
        }
        self.local_ids.push(CompiledLocalId { name, element });
        Some(name)
    }

    /// Compile every child of `index`, dropping the whitespace an author used
    /// to indent element children.
    fn compile_children(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        id: CompiledNodeId,
    ) -> Vec<CompiledNodeId> {
        let Some(node) = source.node(index) else {
            return Vec::new();
        };
        let children = node.children.clone();
        let mut compiled = Vec::with_capacity(children.len());
        for child in &children {
            self.compile_child(source, *child, Some(id), &children, &mut compiled);
        }
        compiled
    }

    /// Record every binding attribute the element declares.
    fn record_bindings(
        &mut self,
        element: &UiSourceElement,
        id: CompiledNodeId,
        has_text_slot: bool,
        line: u32,
    ) {
        let mut declared: Vec<CompiledBindingTarget> = Vec::new();
        for (name, value) in &element.attributes {
            let Some(target) = CompiledBindingTarget::from_attribute(name) else {
                continue;
            };
            if declared.contains(&target) {
                self.error(
                    line,
                    UiCompileErrorKind::DuplicateBinding {
                        attribute: name.clone(),
                    },
                );
                continue;
            }
            declared.push(target);
            let value = &self.substitute(value, line);
            if value.is_empty() {
                self.error(
                    line,
                    UiCompileErrorKind::EmptyBindingName {
                        attribute: name.clone(),
                    },
                );
                continue;
            }
            if value.split_whitespace().count() != 1 || value.trim() != value {
                self.error(
                    line,
                    UiCompileErrorKind::InvalidBindingName {
                        attribute: name.clone(),
                        value: value.clone(),
                    },
                );
                continue;
            }
            if target == CompiledBindingTarget::Text && !has_text_slot {
                self.error(
                    line,
                    UiCompileErrorKind::TextSlotRequired {
                        attribute: name.clone(),
                        tag: element.tag.clone(),
                    },
                );
                continue;
            }
            let name = self.strings.intern(value);
            self.bindings.push(CompiledBinding {
                element: id,
                target,
                name,
            });
        }
    }
}

/// Whether any of `children` is an element, which is what makes the text
/// between them the author's indentation rather than content.
fn holds_elements(source: &UiSourceDocument, children: &[u32]) -> bool {
    children.iter().any(|child| {
        source
            .node(*child)
            .is_some_and(|child| child.element().is_some())
    })
}

/// The parts of an element that are normalized out of its attribute list.
#[derive(Default)]
struct CompiledAttributes {
    dom_id: Option<CompiledStringId>,
    classes: Vec<CompiledStringId>,
    local_id: Option<CompiledStringId>,
    attributes: Vec<CompiledAttribute>,
    inline_style: Vec<acacia_ui_core::compiled::CompiledDeclaration>,
}

/// The writable text slot `children` form, or `None` when replacing the
/// element's text would delete authored content.
fn text_slot(
    children: &[CompiledNodeId],
    nodes: &[CompiledNode],
) -> Option<Option<CompiledNodeId>> {
    writable_text_slot(children.iter().map(|child| {
        (
            *child,
            matches!(
                nodes[child.index() as usize].kind,
                CompiledNodeKind::Text(_)
            ),
        )
    }))
}

/// Whether `value` is an authoring identity.
///
/// One statement of the `data-acacia-id` grammar: a letter, then letters,
/// digits, `-` or `_`. The editor stamps ids against this rather than keeping
/// a second idea of what an identity is.
pub fn is_authoring_identity(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|rest| rest.is_ascii_alphanumeric() || matches!(rest, '-' | '_'))
}
