use super::DomTree;
use acacia_ui_style::{DomAccess, PseudoState};

impl DomAccess for DomTree {
    fn tag(&self, node: u32) -> &str {
        &self.node(node).tag
    }
    fn id(&self, node: u32) -> Option<&str> {
        self.node(node).id.as_deref()
    }
    fn classes(&self, node: u32) -> &[String] {
        &self.node(node).classes
    }
    fn pseudo_state(&self, _: u32) -> PseudoState {
        PseudoState::empty()
    }
    fn parent_idx(&self, node: u32) -> Option<u32> {
        self.node(node).parent
    }
    fn child_count(&self, node: u32) -> usize {
        self.element_children(node).count()
    }
    fn child_at(&self, node: u32, position: usize) -> Option<u32> {
        self.element_children(node).nth(position)
    }
    fn has_content(&self, node: u32) -> bool {
        self.node(node)
            .children
            .iter()
            .any(|&child| self.node(child).is_element() || self.node(child).text().is_some_and(|text| !text.is_empty()))
    }
    fn attribute(&self, node: u32, name: &str) -> Option<&str> {
        self.node(node).attribute(name)
    }
    fn authored_attribute(&self, node: u32, name: &str) -> Option<&str> {
        self.node(node).attribute(name)
    }
    fn is_checked(&self, node: u32) -> bool {
        matches!(self.node(node).attribute("checked"), Some(v) if v != "false" && v != "mixed")
    }
    fn is_disabled(&self, node: u32) -> bool {
        acacia_ui_style::selector::is_control_disabled(
            self,
            node,
            |dom, idx| matches!(dom.node(idx).attribute("disabled"), Some(v) if v != "false"),
        )
    }
    fn is_enabled(&self, node: u32) -> bool {
        acacia_ui_style::selector::is_control_enabled(self, node)
    }
    fn is_read_write(&self, node: u32) -> bool {
        let has_slot = self.element_children(node).next().is_none() && self.direct_text_nodes(node).count() <= 1;
        acacia_ui_style::selector::is_control_read_write(self, node, has_slot)
    }
    fn is_in_range(&self, node: u32) -> bool {
        acacia_ui_style::selector::control_range_status(
            self.tag(node),
            self.attribute(node, "type"),
            self.attribute(node, "min"),
            self.attribute(node, "max"),
            self.attribute(node, "value"),
        ) == Some(true)
    }
    fn is_out_of_range(&self, node: u32) -> bool {
        acacia_ui_style::selector::control_range_status(
            self.tag(node),
            self.attribute(node, "type"),
            self.attribute(node, "min"),
            self.attribute(node, "max"),
            self.attribute(node, "value"),
        ) == Some(false)
    }
    fn is_default(&self, node: u32) -> bool {
        acacia_ui_style::selector::is_default_control(self, node)
    }
    fn is_open(&self, node: u32) -> bool {
        acacia_ui_style::selector::has_open_attribute(self, node)
    }
    fn is_popover_open(&self, _: u32) -> bool {
        false
    }
    fn is_modal(&self, _: u32) -> bool {
        false
    }
    fn select_picker_owner(&self, node: u32) -> Option<u32> {
        let node = self.node(node);
        node.is_select_picker.then_some(node.parent).flatten()
    }
}
