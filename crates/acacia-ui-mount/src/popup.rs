//! The layer a popup is shown in.

pub mod authored;
mod place;

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_api::{UIPopupPlacement, UIPopupSide};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::Display;

use crate::components::{UIControlState, UILayoutState};
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order, ui_parent};
use crate::mounted::MountedUIInstance;

pub use authored::UIPopupTag;
pub use place::{PlacedPopup, place_popup, place_popup_on_side};

/// What a popup opens against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIPopupAnchor {
    /// The box of one mounted entity.
    Element(Entity),
    /// A point in canvas coordinates.
    Point([f32; 2]),
}

/// How a popup behaves while it is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UIPopupBehavior {
    pub modal: bool,
    pub dismiss_on_click_away: bool,
    pub dismiss_on_escape: bool,
}

impl UIPopupBehavior {
    pub fn menu() -> Self {
        Self {
            modal: false,
            dismiss_on_click_away: true,
            dismiss_on_escape: true,
        }
    }

    pub fn modal() -> Self {
        Self {
            modal: true,
            dismiss_on_click_away: false,
            dismiss_on_escape: true,
        }
    }
}

/// A tooltip's anchor being rested on, and when the pointer arrived or left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipHover {
    pub tooltip: Entity,
    pub invoker: Entity,
    pub since: f64,
    pub left_since: Option<f64>,
    pub dismissed: bool,
}

/// One popup, while it is open.
#[derive(Clone, Copy, Debug)]
pub struct OpenPopup {
    pub node: Entity,
    pub anchor: UIPopupAnchor,
    pub placement: UIPopupPlacement,
    /// How it was opened to behave. [`authored::closed_by`] gives what closes
    /// it, which its element may state while it is up.
    pub behavior: UIPopupBehavior,
    pub owner: Option<Entity>,
    origin: Option<[f32; 2]>,
    side: UIPopupSide,
}

impl OpenPopup {
    pub fn origin(&self) -> Option<[f32; 2]> {
        self.origin
    }

    pub fn side(&self) -> UIPopupSide {
        self.side
    }
}

/// The open popups of one mounted document, in the order they opened.
#[derive(Default)]
pub struct UIPopupLayer {
    open: Vec<OpenPopup>,
}

impl UIPopupLayer {
    pub fn is_open(&self, node: Entity) -> bool {
        self.entry(node).is_some()
    }

    pub fn entry(&self, node: Entity) -> Option<&OpenPopup> {
        self.open.iter().find(|popup| popup.node == node)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &OpenPopup> {
        self.open.iter()
    }

    pub fn len(&self) -> usize {
        self.open.len()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    pub fn behavior(&self, node: Entity) -> Option<UIPopupBehavior> {
        self.entry(node).map(|popup| popup.behavior)
    }

    pub(crate) fn modals(&self) -> impl DoubleEndedIterator<Item = Entity> + '_ {
        self.open
            .iter()
            .filter(|popup| popup.behavior.modal)
            .map(|popup| popup.node)
    }

    pub(crate) fn owned_by(&self, node: Entity) -> Vec<Entity> {
        let mut owned = Vec::new();
        let mut frontier = vec![node];
        while let Some(owner) = frontier.pop() {
            for popup in self.open.iter().filter(|popup| popup.owner == Some(owner)) {
                owned.push(popup.node);
                frontier.push(popup.node);
            }
        }
        owned.reverse();
        owned
    }

    pub fn origin(&self, node: Entity) -> Option<[f32; 2]> {
        self.entry(node).and_then(OpenPopup::origin)
    }

    /// Record where a placement pass put `node`, and report
    /// whether that moved it. A popup that did not move keeps its cached
    /// geometry.
    fn place(&mut self, node: Entity, placed: PlacedPopup) -> bool {
        let Some(popup) = self.open.iter_mut().find(|popup| popup.node == node) else {
            return false;
        };
        let moved = popup.origin != Some(placed.origin);
        popup.origin = Some(placed.origin);
        popup.side = placed.side;
        moved
    }

    fn clear_placement(&mut self, node: Entity) -> bool {
        let Some(popup) = self.open.iter_mut().find(|popup| popup.node == node) else {
            return false;
        };
        let moved = popup.origin.is_some();
        popup.origin = None;
        moved
    }
}

impl MountedUIInstance {
    pub fn open_popup(
        &mut self,
        world: &mut World,
        node: Entity,
        anchor: UIPopupAnchor,
        placement: UIPopupPlacement,
        behavior: UIPopupBehavior,
    ) -> bool {
        let owner = self.owner_for(world, anchor);
        self.open_popup_owned(world, node, anchor, placement, behavior, owner)
    }

    pub fn open_popup_owned(
        &mut self,
        world: &mut World,
        node: Entity,
        anchor: UIPopupAnchor,
        placement: UIPopupPlacement,
        behavior: UIPopupBehavior,
        owner: Option<Entity>,
    ) -> bool {
        if self.resolve(world, node).is_err() {
            return false;
        }
        let owner = owner.filter(|&owner| owner != node && !self.popups.owned_by(node).contains(&owner));
        if let Some(popup) = self.popups.open.iter_mut().find(|open| open.node == node) {
            let moved = popup.anchor != anchor || popup.placement != placement;
            let modal_changed = popup.behavior.modal != behavior.modal;
            let changed = moved || popup.behavior != behavior || popup.owner != owner;
            popup.anchor = anchor;
            popup.placement = placement;
            popup.behavior = behavior;
            popup.owner = owner;
            if moved {
                popup.origin = None;
                self.marks.restacked();
            }
            if modal_changed {
                self.structural_readers.input_changed(node);
                self.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
            }
            return changed;
        }
        let select_init = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            crate::systems::controls::select::popup_owner(tree, node).map(|select| {
                let options = crate::systems::controls::select::eligible(tree, select);
                let active = options
                    .iter()
                    .copied()
                    .find(|&option| tree.is_selected(option))
                    .or_else(|| options.first().copied());
                (select, active)
            })
        };
        if let Some((select, active)) = select_init {
            crate::systems::controls::select::set_active(world, self, select, active);
            self.structural_readers.input_changed(select);
            if let Some(mut control) = world.get_component_mut::<UIControlState>(select) {
                control.select.prefix.clear();
            }
            self.mark_dirty_slot(world, select, DirtyFlags::STYLE_DIRTY);
        }
        self.popups.open.push(OpenPopup {
            node,
            anchor,
            placement,
            behavior,
            owner,
            origin: None,
            side: placement.side,
        });
        self.set_value_slot(world, node, authored::OPEN, "true");
        self.structural_readers.input_changed(node);
        self.mark_dirty_slot(world, node, DirtyFlags::all());
        true
    }

    pub fn close_popup(&mut self, world: &mut World, node: Entity) -> bool {
        let Some(index) = self.popups.open.iter().position(|open| open.node == node) else {
            return false;
        };
        self.popups.open.remove(index);
        self.clear_value_slot(world, node, authored::OPEN);
        self.structural_readers.input_changed(node);
        if let Some(hover) = self.tooltip_hover.as_mut().filter(|hover| hover.tooltip == node) {
            hover.dismissed = true;
        }
        let select_owner = {
            let views = UIWorldViews::new(world);
            crate::systems::controls::select::popup_owner(views.tree(self), node)
        };
        if let Some(select) = select_owner {
            self.structural_readers.input_changed(select);
            self.mark_dirty_slot(world, select, DirtyFlags::STYLE_DIRTY);
        }
        self.mark_dirty_slot(world, node, DirtyFlags::all());
        mark_subtree_repaint(world, self, node);
        true
    }

    pub fn close_popup_tree(&mut self, world: &mut World, node: Entity) -> Vec<Entity> {
        let mut closed = self.popups.owned_by(node);
        closed.push(node);
        closed.retain(|&node| self.close_popup(world, node));
        closed
    }

    fn owner_for(&self, world: &World, anchor: UIPopupAnchor) -> Option<Entity> {
        let UIPopupAnchor::Element(node) = anchor else {
            return None;
        };
        self.innermost_popup(world, node)
    }

    pub fn innermost_popup(&self, world: &World, node: Entity) -> Option<Entity> {
        let mut current = Some(node);
        while let Some(entity) = current {
            if self.popups.is_open(entity) {
                return Some(entity);
            }
            current = ui_parent(world, self.root, entity);
        }
        None
    }

    pub fn close_all_popups(&mut self, world: &mut World) -> bool {
        let nodes: Vec<Entity> = self.popups.open.iter().map(|popup| popup.node).collect();
        for node in &nodes {
            self.close_popup(world, *node);
        }
        !nodes.is_empty()
    }

    pub(crate) fn place_open_popups(&mut self, world: &mut World) {
        if self.popups.is_empty() {
            return;
        }
        let viewport = self.popup_viewport();
        let root = self.root();
        let popups: Vec<OpenPopup> = self.popups.open.clone();
        for popup in popups {
            let (uses_anchor, anchor_rect, flips) = {
                let views = UIWorldViews::new(world);
                let tree = views.tree(self);
                let uses_anchor = authored::uses_anchor_placement(tree, popup.node, popup.anchor, root);
                let anchor_rect = match popup.anchor {
                    UIPopupAnchor::Element(node) => crate::systems::coordinates::absolute_layout_rect(
                        tree,
                        &self.layout_tree,
                        &self.inline_layout,
                        node,
                    )
                    .map(|rect| [rect.x(), rect.y(), rect.width(), rect.height()]),
                    UIPopupAnchor::Point([x, y]) => Some([x, y, 0.0, 0.0]),
                };
                let flips = authored::flips_on_side(tree, popup.node, popup.placement.side);
                (uses_anchor, anchor_rect, flips)
            };
            if !uses_anchor {
                if self.popups.clear_placement(popup.node) {
                    mark_subtree_repaint(world, self, popup.node);
                }
                continue;
            }
            let Some(size) = self.popup_box_size(world, popup.node) else {
                continue;
            };
            let Some(anchor) = anchor_rect else {
                continue;
            };
            let placed = if flips {
                place_popup(anchor, size, viewport, popup.placement)
            } else {
                place_popup_on_side(anchor, size, viewport, popup.placement)
            };
            if self.popups.place(popup.node, placed) {
                mark_subtree_repaint(world, self, popup.node);
            }
        }
        crate::systems::layout::geometry::settle(world, self);
    }

    pub fn popup_viewport(&self) -> [f32; 4] {
        if let Some(placement) = self.mount.and_then(|mount| mount.placement) {
            return placement.popup_viewport;
        }
        let [width, height] = self.last_layout_size.unwrap_or(self.reference_resolution);
        [0.0, 0.0, width, height]
    }

    fn popup_box_size(&self, world: &World, node: Entity) -> Option<[f32; 2]> {
        let layout = self.laid_out(world, node)?;
        Some([layout.width(), layout.height()])
    }

    pub(super) fn laid_out(&self, world: &World, node: Entity) -> Option<Rect> {
        self.inline_layout.node_box(node).or_else(|| {
            world
                .get::<UILayoutState>(node)
                .and_then(|l| l.taffy_node)
                .map(|taffy| self.layout_tree.layout(taffy))
        })
    }
}

impl<'a> UITreeView<'a, '_> {
    pub fn is_open_popup(self, entity: Entity) -> bool {
        self.popups.is_open(entity)
    }

    pub(crate) fn modal_popups(self) -> impl DoubleEndedIterator<Item = Entity> + 'a {
        self.popups.modals()
    }

    pub fn is_displayed(self, entity: Entity) -> bool {
        let mut current = Some(entity);
        while let Some(node) = current {
            let Some(style) = self.try_style(node) else {
                return false;
            };
            if style.display == Display::None {
                return false;
            }
            current = self.parent(node);
            if current.is_none() && node != self.root() {
                return false;
            }
        }
        true
    }

    /// Whether `entity` is displayed and no collapsed split pane holds it.
    pub fn is_rendered(self, entity: Entity) -> bool {
        self.is_displayed(entity) && crate::systems::controls::split::shown(self, entity)
    }

    pub fn is_shown(self, entity: Entity) -> bool {
        self.is_rendered(entity) && self.style(entity).visibility == acacia_ui_style::Visibility::Visible
    }
}

fn mark_subtree_repaint(world: &mut World, state: &mut MountedUIInstance, root: Entity) {
    for node in collect_pre_order(world, root) {
        state.placements.invalidate(node);
        state.mark_local(world, node, DirtyFlags::PAINT_DIRTY);
    }
}

#[cfg(test)]
#[path = "tests/popup/mod.rs"]
mod tests;
