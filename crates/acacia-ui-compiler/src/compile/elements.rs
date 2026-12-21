//! Compiling authored elements: identity, attributes, slots, and bindings.

use acacia_ui_api::{UIAuthoringEntry, UIAuthoringEntryKind, UIAuthoringObligation};
use acacia_ui_core::authoring::{BIND_STYLE_ATTRIBUTE, is_author_data_attribute};
use acacia_ui_core::node_document::{
    UIElementNode, UINode, UINodeKind, UIPackageElement, UIPackageRequirement, UISourceLocation, bound_property,
    writable_text_slot,
};
use uuid::Uuid;

#[path = "select.rs"]
mod select;
#[path = "table.rs"]
mod table;

use crate::compile::DocumentBuilder;
use crate::compile::component::{COMPONENT_LINK_REL, COMPONENT_TAG, SLOT_ATTRIBUTE, SLOT_TAG};
use crate::compile::template::{ITEM_KEY_ATTRIBUTE, ITEM_TEMPLATE_ATTRIBUTE, ITEMS_ATTRIBUTE, TEMPLATE_TAG};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{LOCAL_ID_ATTRIBUTE, UISourceDocument, UISourceElement, UISourceNodeKind, UISourceRange};

impl DocumentBuilder<'_> {
    pub(crate) fn compile_node(&mut self, source: &UISourceDocument, index: u32, parent: Option<Uuid>) -> Option<Uuid> {
        let node = source.node(index)?;
        let range = node.range();
        match &node.kind {
            UISourceNodeKind::Text(text) => Some(self.push_text(index, text, range, parent)),
            UISourceNodeKind::Element(element) => Some(self.push_element(source, index, element, range, parent)),
        }
    }

    pub(crate) fn push_node(
        &mut self,
        source_index: u32,
        parent: Option<Uuid>,
        range: UISourceRange,
        kind: UINodeKind,
    ) -> Uuid {
        let (id, instance) = self.allocate_node_identity(source_index);
        let source = UISourceLocation {
            document: self.documents[range.document as usize].clone(),
            line: range.start,
        };
        let idx = self.nodes.len();
        self.nodes.push(UINode {
            id,
            parent,
            instance,
            source,
            kind,
        });
        self.node_indices.insert(id, idx);
        self.source_ranges.insert(id, range);
        id
    }

    pub(crate) fn compile_child(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        parent: Option<Uuid>,
        out: &mut Vec<Uuid>,
    ) {
        let Some(node) = source.node(index) else {
            return;
        };
        if let Some(element) = node.element() {
            if element.tag == "link"
                && element
                    .attribute("rel")
                    .is_some_and(|rel| rel.eq_ignore_ascii_case(COMPONENT_LINK_REL))
            {
                return;
            }
            match element.tag.as_str() {
                "head" | COMPONENT_TAG | TEMPLATE_TAG => return,
                SLOT_TAG => {
                    return self.expand_slot(source, index, element, parent, out);
                }
                tag if self.components.contains(tag) => {
                    return self.expand_use(source, index, element, node.range(), parent, out);
                }
                _ => {}
            }
        }
        if node
            .text()
            .is_some_and(|text| text.bytes().all(|byte| byte.is_ascii_whitespace()))
            && within_svg(source, index)
        {
            return;
        }
        if let Some(child) = self.compile_node(source, index, parent) {
            out.push(child);
        }
    }

    fn push_text(&mut self, source_index: u32, text: &str, range: UISourceRange, parent: Option<Uuid>) -> Uuid {
        let text = self.substitute(text, range);
        self.push_node(source_index, parent, range, UINodeKind::Text(text))
    }

    fn push_element(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        element: &UISourceElement,
        range: UISourceRange,
        parent: Option<Uuid>,
    ) -> Uuid {
        let entry = self.declared_element(&element.tag, range);
        let id = self.push_node(
            index,
            parent,
            range,
            UINodeKind::Element(UIElementNode {
                tag: element.tag.clone(),
                dom_id: None,
                classes: Vec::new(),
                local_id: None,
                attributes: Vec::new(),
                inline_style_css: None,
                is_select_picker: false,
                children: Vec::new(),
            }),
        );
        if let Some(entry) = entry {
            self.record_package_element(&entry, id);
        }

        let is_virtual_table = element.tag == "table"
            && (element.attribute(ITEMS_ATTRIBUTE).is_some() || element.attribute(ITEM_TEMPLATE_ATTRIBUTE).is_some());
        let mut compiled = self.compile_attributes(element, index, id, range);
        let select_children =
            (element.tag == "select").then(|| self.compile_select(source, index, id, range, &mut compiled));
        let picker = select_children.as_ref().and_then(|children| children.first().copied());
        let children = select_children.unwrap_or_else(|| self.compile_children(source, index, id));
        let has_text_slot = self.has_text_slot(&children);
        if !compiled.inline_declarations.is_empty() {
            self.inline_declarations.insert(id, compiled.inline_declarations);
        }
        if let UINodeKind::Element(node) = &mut self.node_mut(id).kind {
            node.dom_id = compiled.dom_id;
            node.classes = compiled.classes;
            node.local_id = compiled.local_id;
            node.attributes = compiled.attributes;
            node.inline_style_css = compiled.inline_style_css;
            node.children = children;
        }
        self.validate_panel(id, range);
        self.record_bindings(element, id, has_text_slot, range);
        self.record_collection_view(element, picker.unwrap_or(id), range);
        if is_virtual_table {
            self.record_table(id, range);
        }
        id
    }

    fn has_text_slot(&self, children: &[Uuid]) -> bool {
        writable_text_slot(
            children
                .iter()
                .map(|&child| (child, matches!(self.node(child).kind, UINodeKind::Text(_)))),
        )
        .is_some()
    }

    fn declared_element(&mut self, tag: &str, range: UISourceRange) -> Option<UIAuthoringEntry> {
        let entry = self.manifest.entry(UIAuthoringEntryKind::Element, tag).cloned();
        if entry.is_none() {
            self.error(range, UICompileErrorKind::UnknownElement { tag: tag.to_owned() });
        }
        entry
    }

    fn record_package_element(&mut self, entry: &UIAuthoringEntry, element: Uuid) {
        let UIAuthoringObligation::Package { owner, .. } = entry.obligation() else {
            return;
        };
        let Some(package) = self.manifest.package(owner) else {
            return;
        };
        let owner_str = owner.as_str();
        let index = match self.packages.iter().position(|known| known.owner == owner_str) {
            Some(index) => index,
            None => {
                let runtime_extension = package.runtime_extension().map(|key| key.as_str().to_owned());
                self.packages.push(UIPackageRequirement {
                    owner: owner_str.to_owned(),
                    schema_version: package.schema_version(),
                    runtime_extension,
                });
                self.packages.len() - 1
            }
        };
        self.package_elements.push(UIPackageElement {
            element,
            entry: entry.id(),
            package: index as u32,
        });
    }

    fn compile_attributes(
        &mut self,
        element: &UISourceElement,
        index: u32,
        id: Uuid,
        range: UISourceRange,
    ) -> CompiledAttributes {
        let mut compiled = CompiledAttributes::default();
        for (name, value) in &element.attributes {
            let value = self.substitute(value, range);
            match name.as_str() {
                "id" => compiled.dom_id = Some(value),
                "class" => {
                    compiled.classes = value.split_ascii_whitespace().map(str::to_owned).collect();
                }
                "style" => {
                    let (css, decls) = self.compile_inline_style(&value, range);
                    compiled.inline_style_css = css;
                    compiled.inline_declarations = decls;
                }
                LOCAL_ID_ATTRIBUTE => compiled.local_id = self.compile_local_id(&value, index, range),
                ITEM_TEMPLATE_ATTRIBUTE | SLOT_ATTRIBUTE => {}
                ITEM_KEY_ATTRIBUTE => {
                    let root = self.node(id).parent.is_none();
                    if self.template.is_none() || !root {
                        self.error(range, UICompileErrorKind::ItemKeyOutsideTemplate);
                    }
                }
                BIND_STYLE_ATTRIBUTE => {}
                _ if bound_property(name).is_some() => {}
                _ if self.manifest.entry(UIAuthoringEntryKind::Attribute, name).is_none()
                    && !is_author_data_attribute(name) =>
                {
                    self.error(range, UICompileErrorKind::UnknownAttribute { name: name.to_owned() });
                }
                _ => {
                    compiled.attributes.push((name.clone(), value));
                }
            }
        }
        compiled
    }

    fn compile_local_id(&mut self, value: &str, index: u32, range: UISourceRange) -> Option<String> {
        if value.is_empty() {
            self.error(range, UICompileErrorKind::EmptyLocalId);
            return None;
        }
        if !is_authoring_identity(value) {
            self.error(
                range,
                UICompileErrorKind::InvalidLocalId {
                    value: value.to_owned(),
                },
            );
            return None;
        }
        let declared = self
            .declared_ids
            .iter()
            .find(|(known, template, _)| known == value && *template == self.template)
            .map(|(_, _, declarer)| *declarer);
        match declared {
            Some(declarer) if declarer != index => {
                self.error(
                    range,
                    UICompileErrorKind::DuplicateLocalId {
                        value: value.to_owned(),
                    },
                );
                return None;
            }
            Some(_) => {}
            None => self.declared_ids.push((value.to_owned(), self.template, index)),
        }
        Some(value.to_owned())
    }

    fn compile_children(&mut self, source: &UISourceDocument, index: u32, id: Uuid) -> Vec<Uuid> {
        let Some(node) = source.node(index) else {
            return Vec::new();
        };
        let children = node.children.clone();
        let mut compiled = Vec::with_capacity(children.len());
        for child in &children {
            self.compile_child(source, *child, Some(id), &mut compiled);
        }
        compiled
    }
}

fn within_svg(source: &UISourceDocument, index: u32) -> bool {
    std::iter::successors(source.node(index).and_then(|node| node.parent), |&ancestor| {
        source.node(ancestor).and_then(|node| node.parent)
    })
    .any(|ancestor| {
        source
            .node(ancestor)
            .and_then(|node| node.element())
            .is_some_and(|element| element.tag == "svg")
    })
}

#[derive(Default)]
struct CompiledAttributes {
    dom_id: Option<String>,
    classes: Vec<String>,
    local_id: Option<String>,
    attributes: Vec<(String, String)>,
    inline_style_css: Option<String>,
    inline_declarations: Vec<acacia_ui_style::Declaration>,
}

/// Whether `value` is an authoring identity.
pub fn is_authoring_identity(value: &str) -> bool {
    let mut characters = value.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|rest| rest.is_ascii_alphanumeric() || matches!(rest, '-' | '_'))
}
