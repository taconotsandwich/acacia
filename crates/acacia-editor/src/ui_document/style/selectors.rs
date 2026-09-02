use acacia_ui_style::{parse_inline_style, Declaration, DomAccess, PseudoState};

use super::UiDocumentElement;

struct StyleMatchNode<'a> {
    element: &'a UiDocumentElement,
    tag: String,
    classes: Vec<String>,
    /// The authored `style` attribute, parsed once, as the cascade reads it.
    inline_style: Vec<Declaration>,
    parent: Option<u32>,
    children: Vec<u32>,
}

/// Read-only adapter from the editor's authoring tree to the canonical Acacia
/// selector DOM contract. It retains the complete tree so sibling and
/// structural selectors see the same relationships as runtime matching.
pub(super) struct StyleMatchTree<'a> {
    nodes: Vec<StyleMatchNode<'a>>,
    target: u32,
}

impl<'a> StyleMatchTree<'a> {
    pub(super) fn for_element(root: &'a UiDocumentElement, element_id: &str) -> Option<Self> {
        let mut nodes = Vec::new();
        let mut target = None;
        push_element(root, None, element_id, &mut nodes, &mut target);
        target.map(|target| Self { nodes, target })
    }

    pub(super) fn target(&self) -> u32 {
        self.target
    }

    pub(super) fn target_inline_style(&self) -> Option<&str> {
        self.attribute(self.target, "style")
    }
}

fn push_element<'a>(
    element: &'a UiDocumentElement,
    parent: Option<u32>,
    target_id: &str,
    nodes: &mut Vec<StyleMatchNode<'a>>,
    target: &mut Option<u32>,
) -> u32 {
    let index = nodes.len() as u32;
    nodes.push(StyleMatchNode {
        element,
        tag: element.tag.to_ascii_lowercase(),
        classes: attribute(element, "class")
            .unwrap_or_default()
            .split_whitespace()
            .map(ToOwned::to_owned)
            .collect(),
        inline_style: attribute(element, "style")
            .map(parse_inline_style)
            .unwrap_or_default(),
        parent,
        children: Vec::new(),
    });
    if element.id == target_id {
        *target = Some(index);
    }

    let children = element
        .element_children()
        .map(|child| push_element(child, Some(index), target_id, nodes, target))
        .collect();
    nodes[index as usize].children = children;
    index
}

fn attribute<'a>(element: &'a UiDocumentElement, name: &str) -> Option<&'a str> {
    element
        .attrs
        .iter()
        .find(|(attribute_name, _)| attribute_name.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn present_boolean_attribute(element: &UiDocumentElement, name: &str) -> bool {
    matches!(attribute(element, name), Some(value) if value != "false")
}

impl DomAccess for StyleMatchTree<'_> {
    fn tag(&self, idx: u32) -> &str {
        &self.nodes[idx as usize].tag
    }

    fn id(&self, idx: u32) -> Option<&str> {
        attribute(self.nodes[idx as usize].element, "id")
    }

    fn classes(&self, idx: u32) -> &[String] {
        &self.nodes[idx as usize].classes
    }

    fn pseudo_state(&self, _idx: u32) -> PseudoState {
        PseudoState::empty()
    }

    fn parent_idx(&self, idx: u32) -> Option<u32> {
        self.nodes[idx as usize].parent
    }

    fn child_count(&self, idx: u32) -> usize {
        self.nodes[idx as usize].children.len()
    }

    fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
        self.nodes[idx as usize].children.get(position).copied()
    }

    fn has_content(&self, idx: u32) -> bool {
        let node = &self.nodes[idx as usize];
        !node.children.is_empty() || !node.element.direct_text_content().is_empty()
    }

    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        attribute(self.nodes[idx as usize].element, name)
    }

    fn inline_declarations(&self, idx: u32) -> &[Declaration] {
        &self.nodes[idx as usize].inline_style
    }

    fn is_checked(&self, idx: u32) -> bool {
        present_boolean_attribute(self.nodes[idx as usize].element, "checked")
    }

    fn is_disabled(&self, idx: u32) -> bool {
        present_boolean_attribute(self.nodes[idx as usize].element, "disabled")
    }
}

pub(super) fn escape_css_identifier(value: &str) -> String {
    let mut output = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            output.push(ch);
        } else {
            output.push('\\');
            output.push(ch);
        }
    }
    output
}
