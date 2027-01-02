//! The authored tree, as the cascade sees it.
//!
//! Selector matching in the editor answers the same question the runtime
//! answers, so it goes through the same [`DomAccess`] contract over the
//! compiler's source tree. The editor keeps no DOM of its own.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ui_compiler::UISourceDocument;
use acacia_ui_style::{Declaration, DomAccess, PseudoState, parse_inline_style};

use super::{element_children, local_id};

fn match_entity(index: u32) -> Entity {
    Entity::new(index, 1)
}

struct StyleMatchNode {
    /// The node in the source tree this match node stands for.
    source: u32,
    classes: Vec<String>,
    /// The authored `style` attribute, parsed once, as the cascade reads it.
    inline_style: Vec<Declaration>,
    parent: Option<u32>,
    children: Vec<u32>,
}

/// Read-only adapter from the authored source tree to the canonical Acacia
/// selector DOM contract. It retains the complete element tree so sibling and
/// structural selectors see the same relationships as runtime matching.
pub(super) struct StyleMatchTree<'a> {
    source: &'a UISourceDocument,
    nodes: Vec<StyleMatchNode>,
    target: u32,
}

impl<'a> StyleMatchTree<'a> {
    pub(super) fn for_element(source: &'a UISourceDocument, element_id: &str) -> Option<Self> {
        let mut nodes = Vec::new();
        let mut target = None;
        push_element(source, source.root(), None, element_id, &mut nodes, &mut target);
        target.map(|target| Self { source, nodes, target })
    }

    pub(super) fn target(&self) -> Entity {
        match_entity(self.target)
    }

    pub(super) fn target_inline_style(&self) -> Option<&str> {
        self.attribute(self.target(), "style")
    }

    fn source_index(&self, idx: Entity) -> u32 {
        self.nodes[idx.index() as usize].source
    }
}

fn push_element(
    source: &UISourceDocument,
    index: u32,
    parent: Option<u32>,
    target_id: &str,
    nodes: &mut Vec<StyleMatchNode>,
    target: &mut Option<u32>,
) -> u32 {
    let matched = nodes.len() as u32;
    nodes.push(StyleMatchNode {
        source: index,
        classes: source
            .attribute(index, "class")
            .unwrap_or_default()
            .split_ascii_whitespace()
            .map(ToOwned::to_owned)
            .collect(),
        inline_style: source
            .attribute(index, "style")
            .map(parse_inline_style)
            .unwrap_or_default(),
        parent,
        children: Vec::new(),
    });
    if local_id(source, index) == Some(target_id) {
        *target = Some(matched);
    }

    let children = element_children(source, index)
        .collect::<Vec<_>>()
        .into_iter()
        .map(|child| push_element(source, child, Some(matched), target_id, nodes, target))
        .collect();
    nodes[matched as usize].children = children;
    matched
}

impl StyleMatchTree<'_> {
    fn present_boolean_attribute(&self, idx: Entity, name: &str) -> bool {
        matches!(self.attribute(idx, name), Some(value) if value != "false")
    }
}

impl DomAccess for StyleMatchTree<'_> {
    fn tag(&self, idx: Entity) -> &str {
        self.source
            .node(self.source_index(idx))
            .and_then(|node| node.element())
            .map(|element| element.tag.as_str())
            .unwrap_or_default()
    }

    fn id(&self, idx: Entity) -> Option<&str> {
        self.attribute(idx, "id")
    }

    fn classes(&self, idx: Entity) -> &[String] {
        &self.nodes[idx.index() as usize].classes
    }

    fn pseudo_state(&self, _idx: Entity) -> PseudoState {
        PseudoState::empty()
    }

    fn parent_idx(&self, idx: Entity) -> Option<Entity> {
        self.nodes[idx.index() as usize].parent.map(match_entity)
    }

    fn child_count(&self, idx: Entity) -> usize {
        self.nodes[idx.index() as usize].children.len()
    }

    fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
        self.nodes[idx.index() as usize]
            .children
            .get(position)
            .copied()
            .map(match_entity)
    }

    fn has_content(&self, idx: Entity) -> bool {
        !self.nodes[idx.index() as usize].children.is_empty()
            || self
                .source
                .direct_text(self.source_index(idx))
                .is_some_and(|text| !text.is_empty())
    }

    fn attribute(&self, idx: Entity, name: &str) -> Option<&str> {
        self.source.attribute(self.source_index(idx), name)
    }

    fn authored_attribute(&self, idx: Entity, name: &str) -> Option<&str> {
        self.attribute(idx, name)
    }

    fn inline_declarations(&self, idx: Entity) -> &[Declaration] {
        &self.nodes[idx.index() as usize].inline_style
    }

    fn is_checked(&self, idx: Entity) -> bool {
        self.present_boolean_attribute(idx, "checked")
    }

    fn is_disabled(&self, idx: Entity) -> bool {
        acacia_ui_style::selector::is_control_disabled(self, idx, |dom, node| {
            dom.present_boolean_attribute(node, "disabled")
        })
    }

    fn is_enabled(&self, idx: Entity) -> bool {
        acacia_ui_style::selector::is_control_enabled(self, idx)
    }

    fn is_read_write(&self, idx: Entity) -> bool {
        let has_slot = self.child_count(idx) == 0;
        acacia_ui_style::selector::is_control_read_write(self, idx, has_slot)
    }

    fn is_in_range(&self, idx: Entity) -> bool {
        acacia_ui_style::selector::control_range_status(
            self.tag(idx),
            self.attribute(idx, "type"),
            self.attribute(idx, "min"),
            self.attribute(idx, "max"),
            self.attribute(idx, "value"),
        ) == Some(true)
    }

    fn is_out_of_range(&self, idx: Entity) -> bool {
        acacia_ui_style::selector::control_range_status(
            self.tag(idx),
            self.attribute(idx, "type"),
            self.attribute(idx, "min"),
            self.attribute(idx, "max"),
            self.attribute(idx, "value"),
        ) == Some(false)
    }

    fn is_default(&self, idx: Entity) -> bool {
        acacia_ui_style::selector::is_default_control(self, idx)
    }

    fn is_open(&self, idx: Entity) -> bool {
        acacia_ui_style::selector::has_open_attribute(self, idx)
    }

    fn is_popover_open(&self, _: Entity) -> bool {
        false
    }

    fn is_modal(&self, _: Entity) -> bool {
        false
    }

    /// The source tree holds a select's options directly, without the
    /// picker the compiler builds around them, so no node is a picker.
    fn select_picker_owner(&self, _: Entity) -> Option<Entity> {
        None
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
