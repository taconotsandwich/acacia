//! The ECS entities of the popup a color or date-like input picks its value in.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;

use super::MountedUIInstance;
use crate::components::{UIControlState, UIElement, UILayoutState, spawn_ui_element};
use crate::ecs_dom::collect_pre_order;
use crate::popup::authored::POPOVER;
use crate::systems::controls::date_field::DateField;
use crate::systems::controls::file::FileSelection;

/// The attribute a picker node names what it is in.
pub(crate) const PART: &str = "part";

impl MountedUIInstance {
    /// Spawn one picker entity: the popup itself under the document root when
    /// `parent` is `None`, otherwise a `div` holding `part` inside `parent`.
    pub(crate) fn push_picker_node(&mut self, world: &mut World, parent: Option<Entity>, part: &str) -> Entity {
        let mut el = UIElement::new(self.canvas, "div");
        el.authored_attributes.push((PART.to_owned(), part.to_owned()));
        el.in_picker = true;
        let parent = match parent {
            Some(parent) => parent,
            None => {
                el.authored_attributes.push((POPOVER.to_owned(), "auto".to_owned()));
                self.root()
            }
        };
        let node = spawn_ui_element(world, el, &self.marks);
        world.set_parent(node, parent);
        if world
            .get::<UILayoutState>(parent)
            .is_some_and(|l| l.taffy_node.is_some())
        {
            self.queue_layout_subtree(parent);
        }
        node
    }

    /// Replace the declarations written on a picker node.
    pub(crate) fn set_picker_style(&mut self, world: &mut World, node: Entity, css: &str) {
        let declarations = acacia_ui_style::parse_inline_style(css);
        let Some(mut el) = world.get_component_mut::<UIElement>(node) else {
            return;
        };
        if el.inline_style.as_deref() == Some(declarations.as_slice()) {
            return;
        }
        el.inline_style = Some(declarations);
        el.style_attribute = std::sync::OnceLock::new();
        self.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
    }

    /// Show `text` in a picker node.
    pub(crate) fn set_picker_text(&mut self, world: &mut World, node: Entity, text: &str) {
        let Some(mut el) = world.get_component_mut::<UIElement>(node) else {
            return;
        };
        if el.text.as_deref() == Some(text) {
            return;
        }
        el.text = Some(text.to_owned());
        self.inline_layout.invalidate_inputs(node);
        self.mark_dirty_slot(
            world,
            node,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
        let has_taffy = world.get::<UILayoutState>(node).is_some_and(|l| l.taffy_node.is_some());
        if has_taffy && !self.inline_layout.manages(node) && !self.inline_layout.contexts.contains_key(&node) {
            self.queue_layout_subtree(node);
            crate::systems::inline_layout::stage_context(world, self, node);
        }
    }

    /// Set or take away an attribute of a picker node.
    pub(crate) fn set_picker_attribute(&mut self, world: &mut World, node: Entity, name: &str, value: Option<&str>) {
        let changed = match value {
            Some(value) => self.set_value_slot(world, node, name, value),
            None => self.clear_value_slot(world, node, name),
        };
        if changed {
            self.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        }
    }

    /// Hold `field` as the segments `input` shows.
    pub(crate) fn set_date_field(&mut self, world: &mut World, input: Entity, field: Option<DateField>) {
        if let Some(mut control) = world.get_component_mut::<UIControlState>(input) {
            control.date_field = field.map(Box::new);
        }
    }

    /// Hold `selection` as the files of `input`, or let them go.
    pub(crate) fn set_file_selection(&mut self, world: &mut World, input: Entity, selection: Option<FileSelection>) {
        if let Some(mut control) = world.get_component_mut::<UIControlState>(input) {
            control.file_selection = selection.map(Box::new);
        }
    }

    /// Show or hide a picker node.
    pub(crate) fn set_picker_shown(&mut self, world: &mut World, node: Entity, shown: bool) {
        self.set_hidden_slot(world, node, !shown);
    }

    /// Restyle the popup and everything in it.
    pub(crate) fn restyle_picker(&mut self, world: &mut World, host: Entity) {
        for node in collect_pre_order(world, host) {
            self.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        }
    }
}
