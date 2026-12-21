//! The hint popover an element's `title` attribute shows.
//!
//! An element with a non-empty `title` owns one internal `popover="hint"`
//! entity parented under the document root, styled as the owner's
//! `::-acacia-tooltip` and hidden from CSS selector child counts.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;

use super::MountedUIInstance;
use crate::components::{UIElement, UIGeneratedChild, UILayoutState, spawn_ui_element};
use crate::ecs_dom::UIWorldViews;
use crate::popup::authored::{POPOVER, TITLE};

impl MountedUIInstance {
    /// The internal hint popover shown for `owner`'s `title`, if it has one.
    pub fn tooltip_node(&self, world: &World, owner: Entity) -> Option<Entity> {
        world.get::<UIElement>(owner).and_then(|el| el.tooltip_node)
    }

    /// Bring `owner`'s internal hint popover in line with its `title`.
    pub(crate) fn sync_tooltip_node(&mut self, world: &mut World, owner: Entity) {
        let Some((existing, is_tooltip)) = world
            .get::<UIElement>(owner)
            .map(|el| (el.tooltip_node, el.tooltip_owner.is_some()))
        else {
            return;
        };
        if is_tooltip {
            return;
        }
        let text = {
            let views = UIWorldViews::new(world);
            views
                .tree(self)
                .value(owner, TITLE)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
        };
        match (text, existing) {
            (Some(text), Some(hint)) => self.write_tooltip_text(world, hint, Some(text)),
            (Some(text), None) => self.create_tooltip_node(world, owner, text),
            (None, Some(hint)) => {
                self.close_popup(world, hint);
                if self.tooltip_hover.is_some_and(|hover| hover.tooltip == hint) {
                    self.tooltip_hover = None;
                }
                self.write_tooltip_text(world, hint, None);
            }
            (None, None) => {}
        }
    }

    fn create_tooltip_node(&mut self, world: &mut World, owner: Entity, text: String) {
        let root = self.root();
        let mut el = UIElement::new(self.canvas, "div");
        el.authored_attributes.push((POPOVER.to_owned(), "hint".to_owned()));
        el.text = Some(text);
        el.tooltip_owner = Some(owner);
        let hint = spawn_ui_element(world, el);
        world.insert(hint, UIGeneratedChild);
        world.set_parent(hint, root);
        if let Some(owner_el) = world.get_component_mut::<UIElement>(owner) {
            owner_el.tooltip_node = Some(hint);
        }
        if world.get::<UILayoutState>(root).is_some_and(|l| l.taffy_node.is_some()) {
            self.queue_layout_subtree(root);
        }
    }

    /// Show `text` in `hint`, or hide it when there is none.
    fn write_tooltip_text(&mut self, world: &mut World, hint: Entity, text: Option<String>) {
        let hidden = text.is_none();
        let unchanged =
            world.get::<UIElement>(hint).is_some_and(|el| el.text == text) && self.is_hidden_at(world, hint) == hidden;
        if unchanged {
            return;
        }
        if let Some(el) = world.get_component_mut::<UIElement>(hint) {
            el.text = text;
        }
        self.set_hidden_slot(world, hint, hidden);
        self.inline_layout.invalidate_inputs(hint);
        self.mark_dirty_slot(
            world,
            hint,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
        let has_taffy = world.get::<UILayoutState>(hint).is_some_and(|l| l.taffy_node.is_some());
        if has_taffy && !self.inline_layout.manages(hint) && !self.inline_layout.contexts.contains_key(&hint) {
            self.queue_layout_subtree(hint);
            crate::systems::inline_layout::stage_context(world, self, hint);
        }
    }
}
