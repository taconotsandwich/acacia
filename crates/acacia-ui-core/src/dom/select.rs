use super::DomTree;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ui_style::{DomAccess, PseudoState};

fn node_entity(index: u32) -> Entity {
    Entity::new(index, 1)
}

impl DomAccess for DomTree {
    fn tag(&self, node: Entity) -> &str {
        &self.node(node.index()).tag
    }
    fn id(&self, node: Entity) -> Option<&str> {
        self.node(node.index()).id.as_deref()
    }
    fn classes(&self, node: Entity) -> &[String] {
        &self.node(node.index()).classes
    }
    fn pseudo_state(&self, _: Entity) -> PseudoState {
        PseudoState::empty()
    }
    fn parent_idx(&self, node: Entity) -> Option<Entity> {
        self.node(node.index()).parent.map(node_entity)
    }
    fn child_count(&self, node: Entity) -> usize {
        self.element_children(node.index()).count()
    }
    fn child_at(&self, node: Entity, position: usize) -> Option<Entity> {
        self.element_children(node.index()).nth(position).map(node_entity)
    }
    fn has_content(&self, node: Entity) -> bool {
        self.node(node.index())
            .children
            .iter()
            .any(|&child| self.node(child).is_element() || self.node(child).text().is_some_and(|text| !text.is_empty()))
    }
    fn attribute(&self, node: Entity, name: &str) -> Option<&str> {
        self.node(node.index()).attribute(name)
    }
    fn authored_attribute(&self, node: Entity, name: &str) -> Option<&str> {
        self.node(node.index()).attribute(name)
    }
    fn is_checked(&self, node: Entity) -> bool {
        matches!(self.node(node.index()).attribute("checked"), Some(v) if v != "false" && v != "mixed")
    }
    fn is_disabled(&self, node: Entity) -> bool {
        acacia_ui_style::selector::is_control_disabled(
            self,
            node,
            |dom, idx| matches!(dom.node(idx.index()).attribute("disabled"), Some(v) if v != "false"),
        )
    }
    fn is_enabled(&self, node: Entity) -> bool {
        acacia_ui_style::selector::is_control_enabled(self, node)
    }
    fn is_read_write(&self, node: Entity) -> bool {
        let has_slot =
            self.element_children(node.index()).next().is_none() && self.direct_text_nodes(node.index()).count() <= 1;
        acacia_ui_style::selector::is_control_read_write(self, node, has_slot)
    }
    fn is_in_range(&self, node: Entity) -> bool {
        acacia_ui_style::selector::control_range_status(
            self.tag(node),
            self.attribute(node, "type"),
            self.attribute(node, "min"),
            self.attribute(node, "max"),
            self.attribute(node, "value"),
        ) == Some(true)
    }
    fn is_out_of_range(&self, node: Entity) -> bool {
        acacia_ui_style::selector::control_range_status(
            self.tag(node),
            self.attribute(node, "type"),
            self.attribute(node, "min"),
            self.attribute(node, "max"),
            self.attribute(node, "value"),
        ) == Some(false)
    }
    fn is_default(&self, node: Entity) -> bool {
        acacia_ui_style::selector::is_default_control(self, node)
    }
    fn is_open(&self, node: Entity) -> bool {
        acacia_ui_style::selector::has_open_attribute(self, node)
    }
    fn is_popover_open(&self, _: Entity) -> bool {
        false
    }
    fn is_modal(&self, _: Entity) -> bool {
        false
    }
    fn select_picker_owner(&self, node: Entity) -> Option<Entity> {
        let node = self.node(node.index());
        node.is_select_picker.then_some(node.parent).flatten().map(node_entity)
    }
}
