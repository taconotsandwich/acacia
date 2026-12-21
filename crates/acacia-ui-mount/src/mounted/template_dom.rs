use acacia_core::Entity;
use acacia_ui_style::{ContainerBox, Declaration, DomAccess, PseudoState, QueryContainers};

use crate::components::UIElement;
use crate::ecs_dom::UITreeView;

pub(super) struct TemplateRootDom<'a, 'w> {
    pub(super) tree: UITreeView<'a, 'w>,
    pub(super) probe: Entity,
    pub(super) parent: Entity,
    pub(super) root: &'a UIElement,
    pub(super) root_child_count: usize,
    pub(super) inline_style: &'a [Declaration],
    pub(super) style_attr: Option<String>,
}

impl DomAccess for TemplateRootDom<'_, '_> {
    fn tag(&self, entity: Entity) -> &str {
        if entity == self.probe {
            &self.root.tag
        } else {
            self.tree.tag(entity)
        }
    }

    fn id(&self, entity: Entity) -> Option<&str> {
        if entity == self.probe {
            self.root.id.as_deref()
        } else {
            self.tree.id(entity)
        }
    }

    fn classes(&self, entity: Entity) -> &[String] {
        if entity == self.probe {
            self.root.classes()
        } else {
            self.tree.classes(entity)
        }
    }

    fn pseudo_state(&self, entity: Entity) -> PseudoState {
        if entity == self.probe {
            PseudoState::empty()
        } else {
            self.tree.pseudo_state(entity)
        }
    }

    fn parent_idx(&self, entity: Entity) -> Option<Entity> {
        if entity == self.probe {
            Some(self.parent)
        } else {
            self.tree.parent_idx(entity)
        }
    }

    fn child_count(&self, entity: Entity) -> usize {
        if entity == self.probe {
            self.root_child_count
        } else {
            self.tree.child_count(entity)
        }
    }

    fn child_at(&self, entity: Entity, position: usize) -> Option<Entity> {
        if entity == self.probe {
            None
        } else {
            self.tree.child_at(entity, position)
        }
    }

    fn prev_element_sibling(&self, entity: Entity) -> Option<Entity> {
        if entity == self.probe {
            None
        } else {
            self.tree.prev_element_sibling(entity)
        }
    }

    fn next_element_sibling(&self, entity: Entity) -> Option<Entity> {
        if entity == self.probe {
            None
        } else {
            self.tree.next_element_sibling(entity)
        }
    }

    fn first_element_child(&self, entity: Entity) -> Option<Entity> {
        if entity == self.probe {
            None
        } else {
            self.tree.first_element_child(entity)
        }
    }

    fn last_element_child(&self, entity: Entity) -> Option<Entity> {
        if entity == self.probe {
            None
        } else {
            self.tree.last_element_child(entity)
        }
    }

    fn attribute(&self, entity: Entity, name: &str) -> Option<&str> {
        if entity == self.probe {
            if name.eq_ignore_ascii_case("style") {
                return self
                    .style_attr
                    .as_deref()
                    .or_else(|| self.root.authored_attribute(name));
            }
            self.root.own_attribute(name)
        } else {
            self.tree.attribute(entity, name)
        }
    }

    fn authored_attribute(&self, entity: Entity, name: &str) -> Option<&str> {
        if entity == self.probe {
            self.root.authored_attribute(name)
        } else {
            self.tree.authored_attribute(entity, name)
        }
    }

    fn inline_declarations(&self, entity: Entity) -> &[Declaration] {
        if entity == self.probe {
            self.inline_style
        } else {
            self.tree.inline_declarations(entity)
        }
    }

    fn is_checked(&self, entity: Entity) -> bool {
        if entity == self.probe {
            matches!(self.root.own_attribute("checked"), Some(v) if v != "false" && v != "mixed")
        } else {
            DomAccess::is_checked(&self.tree, entity)
        }
    }

    fn is_disabled(&self, entity: Entity) -> bool {
        acacia_ui_style::selector::is_control_disabled(
            self,
            entity,
            |dom, node| matches!(dom.attribute(node, "disabled"), Some(v) if v != "false"),
        )
    }

    fn is_enabled(&self, entity: Entity) -> bool {
        acacia_ui_style::selector::is_control_enabled(self, entity)
    }

    fn is_read_write(&self, entity: Entity) -> bool {
        if entity == self.probe {
            acacia_ui_style::selector::is_control_read_write(self, entity, self.root_child_count == 0)
        } else {
            DomAccess::is_read_write(&self.tree, entity)
        }
    }

    fn is_in_range(&self, entity: Entity) -> bool {
        if entity == self.probe {
            acacia_ui_style::selector::control_range_status(
                self.tag(entity),
                self.attribute(entity, "type"),
                self.attribute(entity, "min"),
                self.attribute(entity, "max"),
                self.attribute(entity, "value"),
            ) == Some(true)
        } else {
            DomAccess::is_in_range(&self.tree, entity)
        }
    }

    fn is_out_of_range(&self, entity: Entity) -> bool {
        if entity == self.probe {
            acacia_ui_style::selector::control_range_status(
                self.tag(entity),
                self.attribute(entity, "type"),
                self.attribute(entity, "min"),
                self.attribute(entity, "max"),
                self.attribute(entity, "value"),
            ) == Some(false)
        } else {
            DomAccess::is_out_of_range(&self.tree, entity)
        }
    }

    fn is_default(&self, entity: Entity) -> bool {
        acacia_ui_style::selector::is_default_control(self, entity)
    }

    fn is_open(&self, entity: Entity) -> bool {
        if entity == self.probe {
            acacia_ui_style::selector::has_open_attribute(self, entity)
        } else {
            DomAccess::is_open(&self.tree, entity)
        }
    }

    fn is_popover_open(&self, entity: Entity) -> bool {
        if entity == self.probe {
            false
        } else {
            DomAccess::is_popover_open(&self.tree, entity)
        }
    }

    fn is_modal(&self, entity: Entity) -> bool {
        if entity == self.probe {
            false
        } else {
            DomAccess::is_modal(&self.tree, entity)
        }
    }

    fn select_picker_owner(&self, entity: Entity) -> Option<Entity> {
        if entity == self.probe {
            None
        } else {
            DomAccess::select_picker_owner(&self.tree, entity)
        }
    }

    fn is_indeterminate(&self, entity: Entity) -> bool {
        if entity == self.probe {
            if self.root.tag == "progress" {
                self.root
                    .own_attribute("value")
                    .and_then(acacia_ui_controls::parse_value)
                    .is_none()
            } else {
                matches!(self.root.own_attribute("checked"), Some("mixed"))
            }
        } else {
            DomAccess::is_indeterminate(&self.tree, entity)
        }
    }
}

pub(super) struct TemplateRootContainers<'a, 'w> {
    pub(super) inner: crate::containers::Containers<'a, 'w>,
    pub(super) probe: Entity,
    pub(super) parent: Entity,
}

impl QueryContainers for TemplateRootContainers<'_, '_> {
    fn query_container(&self, element: Entity, name: Option<&str>) -> Option<ContainerBox> {
        if element == self.probe {
            self.inner.query_ancestor(Some(self.parent), name)
        } else {
            self.inner.query_container(element, name)
        }
    }
}
