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
        self.node(node).children.iter().any(|&child| {
            self.node(child).is_element()
                || self.node(child).text().is_some_and(|text| !text.is_empty())
        })
    }
    fn attribute(&self, node: u32, name: &str) -> Option<&str> {
        self.node(node).attribute(name)
    }
    fn is_checked(&self, node: u32) -> bool {
        self.node(node).attribute("checked").is_some()
    }
    fn is_disabled(&self, node: u32) -> bool {
        self.node(node).attribute("disabled").is_some()
    }
}
