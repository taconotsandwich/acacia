//! The default `<summary>` a `<details>` shows when no direct `<summary>` was authored.

use acacia_core::Entity;
use acacia_ecs::{Children, World};

use super::MountedUIInstance;
use crate::components::{UIElement, UIGeneratedChild, UILayoutState, spawn_ui_element};
use crate::ecs_dom::ui_children;

/// Default label shown when a `<details>` has no direct `<summary>` child.
pub(crate) const DEFAULT_SUMMARY_TEXT: &str = "Details";

impl MountedUIInstance {
    /// Ensure a `<details>` without an authored direct `<summary>` owns an
    /// internal default `<summary>` child at position 0.
    pub(crate) fn sync_default_summary(&mut self, world: &mut World, details: Entity) {
        let needs_check = world
            .get::<UIElement>(details)
            .is_some_and(|el| el.tag == "details" && el.default_summary.is_none());
        if !needs_check {
            return;
        }
        let has_authored_summary = ui_children(world, details)
            .into_iter()
            .any(|child| world.get::<UIElement>(child).is_some_and(|el| el.tag == "summary"));
        if has_authored_summary {
            return;
        }
        let mut el = UIElement::new(self.canvas, "summary");
        el.text = Some(DEFAULT_SUMMARY_TEXT.to_owned());
        el.default_summary_owner = Some(details);
        let summary = spawn_ui_element(world, el, &self.marks);
        world.insert(summary, UIGeneratedChild);
        world.set_parent(summary, details);
        if let Some(mut children) = world.get_component_mut::<Children>(details)
            && let Some(pos) = children.0.iter().position(|&c| c == summary)
            && pos != 0
        {
            children.0.remove(pos);
            children.0.insert(0, summary);
        }
        if let Some(mut details_el) = world.get_component_mut::<UIElement>(details) {
            details_el.default_summary = Some(summary);
        }
        if world
            .get::<UILayoutState>(details)
            .is_some_and(|l| l.taffy_node.is_some())
        {
            self.queue_layout_subtree(details);
        }
    }
}
