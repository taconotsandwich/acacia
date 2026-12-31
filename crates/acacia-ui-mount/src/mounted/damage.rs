use acacia_core::Entity;
use acacia_ecs::{Children, World};
use acacia_ui_layout::DirtyFlags;

use super::MountedUIInstance;
use crate::components::{UIElement, UILayoutState};
use crate::ecs_dom::{collect_pre_order, ui_parent};

impl MountedUIInstance {
    /// Mark what one change costs, and what it costs the entities around it.
    ///
    /// A layout change resizes every ancestor's content, and a style change
    /// reaches every descendant through inheritance, so both fan out from the
    /// entity that changed along [`Parent`]/[`Children`].
    pub fn mark_dirty_slot(&mut self, world: &mut World, entity: Entity, flags: DirtyFlags) {
        if flags.intersects(DirtyFlags::LAYOUT_DIRTY) {
            self.inline_layout.invalidate_inputs(entity);
            self.placements.invalidate(entity);
        }
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.mark(flags);
        }
        if flags.intersects(DirtyFlags::LAYOUT_DIRTY) {
            let mut current = ui_parent(world, self.root, entity);
            while let Some(parent) = current {
                if world
                    .get::<UILayoutState>(parent)
                    .is_some_and(|l| l.dirty().contains(DirtyFlags::LAYOUT_DIRTY))
                {
                    break;
                }
                if let Some(mut layout) = world.get_component_mut::<UILayoutState>(parent) {
                    layout.mark(DirtyFlags::LAYOUT_DIRTY);
                }
                current = ui_parent(world, self.root, parent);
            }
        }
        if flags.intersects(DirtyFlags::STYLE_DIRTY) {
            let tooltip = world.get::<UIElement>(entity).and_then(|el| el.tooltip_node);
            if let Some(hint) = tooltip
                && let Some(mut layout) = world.get_component_mut::<UILayoutState>(hint)
            {
                layout.mark(DirtyFlags::STYLE_DIRTY);
            }
            self.style_dirty_stack.clear();
            if let Some(children) = world.get::<Children>(entity) {
                self.style_dirty_stack.extend(children.0.iter().copied());
            }
            while let Some(child) = self.style_dirty_stack.pop() {
                if let Some(children) = world.get::<Children>(child) {
                    self.style_dirty_stack.extend(children.0.iter().copied());
                }
                if let Some(mut layout) = world.get_component_mut::<UILayoutState>(child) {
                    layout.mark(DirtyFlags::STYLE_DIRTY);
                }
                let hint = world.get::<UIElement>(child).and_then(|el| el.tooltip_node);
                if let Some(hint) = hint
                    && let Some(mut layout) = world.get_component_mut::<UILayoutState>(hint)
                {
                    layout.mark(DirtyFlags::STYLE_DIRTY);
                }
            }
        }
    }

    /// Mark every live entity in this document, for a viewport, stylesheet or
    /// font database change.
    pub fn mark_all_dirty(&mut self, world: &mut World, flags: DirtyFlags) {
        let nodes = collect_pre_order(world, self.root);
        for entity in nodes {
            if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
                layout.mark(flags);
            }
        }
    }

    /// Whether the compositor carries the opacity of any entity of this
    /// canvas, read without visiting one.
    pub fn any_composited(&self) -> bool {
        self.marks.composited()
    }

    /// Whether any live entity in this document is waiting for `flags`.
    ///
    /// The canvas counts the marks of every entity made for it, in the
    /// document or held outside it, so a count of none answers without a
    /// walk; any other count is settled by the entities of the document.
    pub fn any_dirty(&self, world: &World, flags: DirtyFlags) -> bool {
        if !self.marks.any(flags) {
            return false;
        }
        let views = crate::ecs_dom::UIWorldViews::new(world);
        let tree = views.tree(self);
        tree.pre_order().any(|entity| tree.dirty(entity).intersects(flags))
    }

    /// Mark local flags on a single entity without propagating to ancestors or
    /// descendants.
    pub fn mark_local(&self, world: &mut World, entity: Entity, flags: DirtyFlags) {
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.mark(flags);
        }
    }

    /// Clear `flags` on a single entity.
    pub fn clear_dirty(&self, world: &mut World, entity: Entity, flags: DirtyFlags) {
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.clear(flags);
        }
    }
}
