use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;

use super::{MountedSelection, MountedUIInstance};
use crate::components::{UIControlState, UIElement};
use crate::ecs_dom::UIWorldViews;

impl MountedUIInstance {
    /// What the element at `entity` has selected.
    pub fn selection_at(&self, world: &World, entity: Entity) -> MountedSelection {
        world
            .get::<UIControlState>(entity)
            .map(|c| c.selection.clone())
            .unwrap_or_default()
    }

    /// Replace what `entity` has selected, reporting whether it changed.
    pub fn set_selection_slot(&mut self, world: &mut World, entity: Entity, selection: MountedSelection) -> bool {
        let (is_select, selection) = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            let is_select = crate::systems::controls::select::is_select(tree, entity);
            let Ok(selection) = self.normalized_selection(world, entity, selection) else {
                return false;
            };
            let Some(selection) = crate::systems::controls::panels::normalize(tree, entity, selection) else {
                return false;
            };
            (is_select, selection)
        };
        if world
            .get::<UIControlState>(entity)
            .is_some_and(|c| c.selection == selection)
        {
            return false;
        }
        if self.keyed_view(entity).is_some() {
            let id = self.identify(entity);
            if let Some(pending) = self
                .pending_selections
                .iter_mut()
                .find(|pending| pending.element == entity)
            {
                pending.id = id;
                pending.selection = selection.clone();
            } else {
                self.pending_selections.push(super::keyed::PendingSelection {
                    element: entity,
                    id,
                    selection: selection.clone(),
                });
            }
        }
        if let Some(control) = world.get_component_mut::<UIControlState>(entity) {
            control.selection = selection;
        }
        self.structural_readers.selection_changed(entity);
        crate::systems::controls::panels::selection_changed(world, self, entity);
        if is_select {
            self.mark_dirty_slot(world, entity, DirtyFlags::LAYOUT_DIRTY);
            let (options, selected_content, selected_label) = {
                let views = UIWorldViews::new(world);
                let tree = views.tree(self);
                let options: Vec<Entity> = crate::systems::controls::select::options(tree, entity);
                let content = crate::systems::controls::select::selected_content(tree, entity);
                let label = content.map(|_| crate::systems::controls::select::selected_label(tree, entity));
                (options, content, label)
            };
            for option in options {
                self.mark_dirty_slot(world, option, DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
            if let (Some(content), Some(label)) = (selected_content, selected_label) {
                let _ = self.write_text_slot(world, content, &label);
            }
        } else {
            self.sync_selection_aria(world, entity);
        }
        self.mark_dirty_slot(world, entity, DirtyFlags::PAINT_DIRTY);
        let children: Vec<Entity> = {
            let views = UIWorldViews::new(world);
            views.tree(self).element_children(entity).collect()
        };
        for child in children {
            self.mark_dirty_slot(world, child, DirtyFlags::STYLE_DIRTY);
        }
        true
    }

    pub(crate) fn sync_selection_aria(&mut self, world: &mut World, owner: Entity) {
        let (is_select, is_tabs, is_table, children) = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            let tag = tree.tag(owner);
            (
                crate::systems::controls::select::is_select(tree, owner),
                tag == "acacia-tabs",
                tag == "table",
                tree.element_children(owner).collect::<Vec<_>>(),
            )
        };
        if is_select {
            return;
        }
        let is_keyed_view = self.keyed_view(owner).is_some();
        for child in children {
            let (participates, selected) = {
                let views = UIWorldViews::new(world);
                let tree = views.tree(self);
                let participates = if is_tabs {
                    tree.tag(child) == "acacia-tab"
                } else if is_keyed_view {
                    tree.item_key(child).is_some()
                } else {
                    !is_table
                };
                (participates, participates && tree.is_selected(child))
            };
            if !participates {
                continue;
            }
            self.sync_aria_selected_node(world, child, selected);
        }
    }

    fn sync_aria_selected_node(&mut self, world: &mut World, child: Entity, selected: bool) {
        if selected {
            self.set_value_slot(world, child, "aria-selected", "true");
        } else {
            let (current_selected, authored_aria) = {
                let views = UIWorldViews::new(world);
                let tree = views.tree(self);
                (
                    tree.value(child, "aria-selected").is_some_and(|v| v != "false"),
                    world
                        .get::<UIElement>(child)
                        .is_some_and(|el| el.authored_attribute("aria-selected").is_some()),
                )
            };
            if current_selected {
                if authored_aria {
                    self.set_value_slot(world, child, "aria-selected", "false");
                } else {
                    self.clear_value_slot(world, child, "aria-selected");
                }
            }
        }
    }
}
