//! The layer a popup is shown in.
//!
//! A popup is an authored subgraph shown somewhere other than where it was
//! written: a menu under the button that opens it, a dialog over the screen, a
//! tooltip beside the word it explains. Nothing about the document changes when
//! one opens. The subgraph is not copied, its nodes are not moved, and the
//! identities they were mounted with stay the identities they had -- what a
//! popup adds is a projection: while the popup is open, the layer decides where
//! its root box sits and when its subtree is drawn and pointed at, and every
//! pass reads that one answer instead of the flow position.
//!
//! That is why the layer holds node indices rather than a tree of its own.
//! Reparenting would change what the document says, cloning would give the same
//! authored element two identities, and either would mean a popup's contents
//! were addressed differently from every other element. A projection has
//! neither problem: `#menu` is `#menu` whether it is open or closed, and one
//! command reaches it either way.
//!
//! A popup also states how it behaves while it is up: whether it owns the
//! pointer and the keys, and what closes it. That is recorded here beside the
//! placement because it is one fact about one open popup, but nothing in this
//! module acts on it -- the router reads it, because a press and a key are
//! things only the router sees.

mod arrow;
pub mod authored;
mod place;

use acacia_core::Rect;
use acacia_ui_api::{UIPopupPlacement, UIPopupSide};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::Display;

use crate::mounted::{MountedDom, MountedUIInstance};

pub use authored::UIPopupTag;
pub use place::{PlacedPopup, place_popup, place_popup_on_side};

/// What a popup opens against.
///
/// An element anchor is followed: the popup is placed against the box that
/// element has this frame, so an anchor that moves takes its popup with it. A
/// point is a box of no size, which is what a gesture that opened a popup where
/// the pointer was has to anchor to -- the pointer has left by the time the
/// popup is on screen, and the place it was is what the popup belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIPopupAnchor {
    /// The box of one mounted node.
    Element(u32),
    /// A point in canvas coordinates.
    Point([f32; 2]),
}

/// How a popup behaves while it is up.
///
/// These are three separate answers rather than a kind, because the things
/// people call popups do not sort into kinds: a menu light-dismisses without
/// owning anything, a modal dialog owns everything and dismisses on neither, a
/// non-modal dialog owns nothing and dismisses on Escape alone. Naming the
/// three behaviours instead of the three widgets lets one manager be all of
/// them, which is what the commits above this one build on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UIPopupBehavior {
    /// Whether it owns the window's pointer and keys for as long as it is up.
    /// Nothing outside a modal popup can be pointed at or focused, on its own
    /// canvas or on any other the window holds.
    pub modal: bool,
    /// Whether a press that lands away from every open popup closes it. That
    /// press reaches nothing else, unless it lands on what the popup was
    /// opened from; a tooltip takes no press.
    pub dismiss_on_click_away: bool,
    /// Whether Escape closes it.
    pub dismiss_on_escape: bool,
}

impl UIPopupBehavior {
    /// What a menu does: it goes away when it is pressed away from or escaped,
    /// and while it is up it takes only the press that closes it.
    pub fn menu() -> Self {
        Self {
            modal: false,
            dismiss_on_click_away: true,
            dismiss_on_escape: true,
        }
    }

    /// What a modal dialog does: it owns the pointer and the keys, and a press
    /// outside it does nothing at all -- cancelling is a thing a person asks
    /// for, with the key or with a button, rather than something they fall
    /// into.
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
    /// The tooltip the invoker points to.
    pub tooltip: u32,
    /// The invoker element carrying `interestfor`.
    pub invoker: u32,
    /// When the pointer arrived, on the world clock.
    pub since: f64,
    /// When the pointer left while the tooltip was open (`interest-delay-end`), if waiting to close.
    pub left_since: Option<f64>,
    pub dismissed: bool,
}

/// One popup, while it is open.
#[derive(Clone, Copy, Debug)]
pub struct OpenPopup {
    /// The node whose subgraph the popup projects.
    pub node: u32,
    /// What the popup is placed against.
    pub anchor: UIPopupAnchor,
    /// Where it was asked to open.
    pub placement: UIPopupPlacement,
    /// What it owns while it is up, and what closes it.
    pub behavior: UIPopupBehavior,
    /// The popup this one was opened from, when it was opened from one. A
    /// popup that goes away takes what it opened with it, however deeply
    /// nested: a submenu belongs to the menu it hangs off, not to the window.
    pub owner: Option<u32>,
    /// Where the last placement pass put it, or `None` before the first one
    /// has run. An unplaced popup is drawn where it was authored, which is the
    /// only answer available until a frame has measured it.
    origin: Option<[f32; 2]>,
    /// The side the last placement pass settled on.
    side: UIPopupSide,
    /// The element inside it that points at the anchor, and how far the last
    /// placement pass moved that element to keep it pointing there.
    arrow: Option<(u32, [f32; 2])>,
}

impl OpenPopup {
    /// Where this popup's box sits, once a pass has placed it.
    pub fn origin(&self) -> Option<[f32; 2]> {
        self.origin
    }

    /// The side it opened on after collision handling.
    pub fn side(&self) -> UIPopupSide {
        self.side
    }
}

/// The open popups of one mounted document, in the order they opened.
///
/// The order is the order they are drawn and pointed at in, so a popup opened
/// from inside another is over it, and reading it backwards reads the window
/// from the front. That single order is what makes ownership decidable: the
/// popup a person sees on top is the last one in this list, and it is the one
/// a press or a key reaches first.
#[derive(Default)]
pub struct UIPopupLayer {
    open: Vec<OpenPopup>,
}

impl UIPopupLayer {
    /// Whether `node` is projected right now.
    pub fn is_open(&self, node: u32) -> bool {
        self.entry(node).is_some()
    }

    /// The record of one open popup.
    pub fn entry(&self, node: u32) -> Option<&OpenPopup> {
        self.open.iter().find(|popup| popup.node == node)
    }

    /// Every open popup, in the order they opened, so reading it backwards
    /// reads the document from the front.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &OpenPopup> {
        self.open.iter()
    }

    /// How many are open.
    pub fn len(&self) -> usize {
        self.open.len()
    }

    /// Whether none is open.
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// How the popup on `node` behaves, when one is open there.
    pub fn behavior(&self, node: u32) -> Option<UIPopupBehavior> {
        self.entry(node).map(|popup| popup.behavior)
    }

    /// Every open modal popup, in the order they opened, so reading it
    /// backwards names the one that owns the keys first.
    pub(crate) fn modals(&self) -> impl DoubleEndedIterator<Item = u32> + '_ {
        self.open
            .iter()
            .filter(|popup| popup.behavior.modal)
            .map(|popup| popup.node)
    }

    /// Every popup opened from `node`, directly or through one it opened.
    ///
    /// The deepest come first, so closing them in this order never leaves a
    /// popup up whose owner has already gone.
    pub(crate) fn owned_by(&self, node: u32) -> Vec<u32> {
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

    /// Where `node`'s box sits while it is a placed popup.
    ///
    /// This is the one question the coordinate pass asks, and it answers
    /// `None` for every node that is not one -- which is nearly all of them --
    /// so an ordinary box costs a lookup and nothing else.
    pub fn origin(&self, node: u32) -> Option<[f32; 2]> {
        self.entry(node).and_then(OpenPopup::origin)
    }

    /// How far `node` is moved from where its parent laid it out, while it is
    /// the arrow of an open popup. Like [`Self::origin`], this is asked of
    /// every box and answers `None` for nearly all of them.
    pub(crate) fn nudge(&self, node: u32) -> Option<[f32; 2]> {
        self.open
            .iter()
            .find_map(|popup| popup.arrow.filter(|(arrow, _)| *arrow == node))
            .map(|(_, nudge)| nudge)
    }

    /// Record where a placement pass put `node` and its arrow, and report
    /// whether that moved either. A popup that did not move keeps its cached
    /// geometry.
    fn place(&mut self, node: u32, placed: PlacedPopup, arrow: Option<(u32, [f32; 2])>) -> bool {
        let Some(popup) = self.open.iter_mut().find(|popup| popup.node == node) else {
            return false;
        };
        let moved = popup.origin != Some(placed.origin) || popup.arrow != arrow;
        popup.origin = Some(placed.origin);
        popup.side = placed.side;
        popup.arrow = arrow;
        moved
    }

    /// Clear anchor placement for a popup positioned by CSS layout instead.
    fn clear_placement(&mut self, node: u32) -> bool {
        let Some(popup) = self.open.iter_mut().find(|popup| popup.node == node) else {
            return false;
        };
        let moved = popup.origin.is_some() || popup.arrow.is_some();
        popup.origin = None;
        popup.arrow = None;
        moved
    }
}

impl MountedUIInstance {
    /// Open `node` as a popup against `anchor`, and report whether that changed
    /// anything.
    ///
    /// Opening one that is already open restates its anchor, placement and
    /// behaviour without moving it in the order: a popup that is already on
    /// screen has not opened again, and a caller that repeats itself does not
    /// disturb what is over it.
    pub fn open_popup(
        &mut self,
        node: u32,
        anchor: UIPopupAnchor,
        placement: UIPopupPlacement,
        behavior: UIPopupBehavior,
    ) -> bool {
        let owner = self.owner_for(anchor);
        self.open_popup_owned(node, anchor, placement, behavior, owner)
    }

    /// Open `node` as a popup that `owner` owns, and report whether that
    /// changed anything.
    ///
    /// A popup opened where a pointer was has no anchor element to be owned
    /// through, so what opened it says: a context menu raised inside a dialog
    /// belongs to that dialog and goes when it does.
    pub fn open_popup_owned(
        &mut self,
        node: u32,
        anchor: UIPopupAnchor,
        placement: UIPopupPlacement,
        behavior: UIPopupBehavior,
        owner: Option<u32>,
    ) -> bool {
        if !self.is_live(node) {
            return false;
        }
        // A popup that owned itself, directly or around a cycle, could never
        // be closed: closing it would close it again. An anchor inside the
        // popup it opens is an authoring mistake rather than an ownership.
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
            }
            if modal_changed {
                self.structural_readers.input_changed(node);
                if let Some(mut live) = self.live_node_mut(node) {
                    live.mark_dirty(DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
                }
            }
            return changed;
        }
        if let Some(select) = crate::systems::controls::select::popup_owner(self.view(), node) {
            let options = crate::systems::controls::select::eligible(self.view(), select);
            let active = options
                .iter()
                .copied()
                .find(|&option| self.view().is_selected(option))
                .or_else(|| options.first().copied());
            crate::systems::controls::select::set_active(self, select, active);
            self.structural_readers.input_changed(select);
            if let Some(mut live) = self.live_node_mut(select) {
                live.select_mut().prefix.clear();
                live.mark_dirty(DirtyFlags::STYLE_DIRTY);
            }
        }
        self.popups.open.push(OpenPopup {
            node,
            anchor,
            placement,
            behavior,
            owner,
            origin: None,
            side: placement.side,
            arrow: None,
        });
        if let Some(mut live) = self.live_node_mut(node) {
            live.set_value(authored::OPEN, "true");
        }
        self.structural_readers.input_changed(node);
        // Being projected is a used-value change -- the box leaves its
        // author's flow -- so the style pass has to say it again, and what it
        // says lays the document out and paints it once more.
        if let Some(mut live) = self.live_node_mut(node) {
            live.mark_dirty(DirtyFlags::all());
        }
        true
    }

    /// Close the popup on `node`, and report whether one was open.
    pub fn close_popup(&mut self, node: u32) -> bool {
        let Some(index) = self.popups.open.iter().position(|open| open.node == node) else {
            return false;
        };
        self.popups.open.remove(index);
        if let Some(mut live) = self.live_node_mut(node) {
            live.remove_value(authored::OPEN);
        }
        self.structural_readers.input_changed(node);
        if let Some(hover) = self.tooltip_hover.as_mut().filter(|hover| hover.tooltip == node) {
            hover.dismissed = true;
        }
        if let Some(select) = crate::systems::controls::select::popup_owner(self.view(), node) {
            self.structural_readers.input_changed(select);
            if let Some(mut live) = self.live_node_mut(select) {
                live.mark_dirty(DirtyFlags::STYLE_DIRTY);
            }
        }
        if let Some(mut live) = self.live_node_mut(node) {
            live.mark_dirty(DirtyFlags::all());
        }
        mark_subtree_repaint(self, node);
        true
    }

    /// Close `node` and everything it opened, answering what closed, deepest
    /// first.
    ///
    /// A popup is a lid over the document and over the popups under it, so what
    /// it opened cannot outlive it: a submenu of a menu that has gone would
    /// stand over nothing, anchored to a box that is back in its author's flow.
    pub fn close_popup_tree(&mut self, node: u32) -> Vec<u32> {
        let mut closed = self.popups.owned_by(node);
        closed.push(node);
        closed.retain(|&node| self.close_popup(node));
        closed
    }

    /// The popup an anchor sits inside, which is the popup that owns whatever
    /// opens against it.
    fn owner_for(&self, anchor: UIPopupAnchor) -> Option<u32> {
        let UIPopupAnchor::Element(node) = anchor else {
            return None;
        };
        self.innermost_popup(node)
    }

    /// The open popup `node` sits inside, innermost first, or `None` where it
    /// sits in the document itself.
    pub fn innermost_popup(&self, node: u32) -> Option<u32> {
        let mut current = Some(node);
        while let Some(idx) = current {
            if self.popups.is_open(idx) {
                return Some(idx);
            }
            current = self.view().parent(idx);
        }
        None
    }

    /// Close every popup, and report whether any was open. A document being
    /// replaced takes its projections with it.
    pub fn close_all_popups(&mut self) -> bool {
        let nodes: Vec<u32> = self.popups.open.iter().map(|popup| popup.node).collect();
        for node in &nodes {
            self.close_popup(*node);
        }
        !nodes.is_empty()
    }

    /// Place every open popup against what it is anchored to, and repaint the
    /// ones that moved.
    ///
    /// Popups are placed in the order they opened, so one anchored inside
    /// another is placed against a box that has already been put where it
    /// belongs this frame.
    pub(crate) fn place_open_popups(&mut self) {
        if self.popups.is_empty() {
            return;
        }
        let viewport = self.popup_viewport();
        let root = self.root();
        let popups: Vec<OpenPopup> = self.popups.open.clone();
        for popup in popups {
            if !authored::uses_anchor_placement(self.view(), popup.node, popup.anchor, root) {
                if self.popups.clear_placement(popup.node) {
                    mark_subtree_repaint(self, popup.node);
                }
                continue;
            }
            let Some(size) = self.popup_box_size(popup.node) else {
                continue;
            };
            let anchor = match popup.anchor {
                UIPopupAnchor::Element(node) => {
                    match crate::systems::coordinates::absolute_layout_rect(
                        self.view(),
                        &self.layout_tree,
                        &self.inline_layout,
                        node,
                    ) {
                        Some(rect) => [rect.x, rect.y, rect.width, rect.height],
                        None => continue,
                    }
                }
                UIPopupAnchor::Point([x, y]) => [x, y, 0.0, 0.0],
            };
            let placed = if authored::flips_on_side(self.view(), popup.node, popup.placement.side) {
                place_popup(anchor, size, viewport, popup.placement)
            } else {
                place_popup_on_side(anchor, size, viewport, popup.placement)
            };
            let arrow = self.arrow_nudge(popup.node, placed, anchor);
            if self.popups.place(popup.node, placed, arrow) {
                mark_subtree_repaint(self, popup.node);
            }
        }
        crate::systems::layout::geometry::settle(self);
    }

    /// The box this canvas's popups are kept inside, in its own space.
    ///
    /// A canvas mounted in another keeps them inside the canvas its window
    /// draws the two in, not inside its element: a popup is drawn over the
    /// whole window, the way one opened by a component a Slint container
    /// embeds is.
    pub fn popup_viewport(&self) -> [f32; 4] {
        if let Some(placement) = self.mount.and_then(|mount| mount.placement) {
            return placement.popup_viewport;
        }
        let [width, height] = self.last_layout_size.unwrap_or(self.reference_resolution);
        [0.0, 0.0, width, height]
    }

    /// The box layout gave one popup's own node, which is what a placement is
    /// measured with.
    fn popup_box_size(&self, node: u32) -> Option<[f32; 2]> {
        let layout = self.laid_out(node)?;
        Some([layout.width, layout.height])
    }

    /// The box layout gave `node`, relative to its parent.
    fn laid_out(&self, node: u32) -> Option<Rect> {
        self.inline_layout.node_box(node).or_else(|| {
            self.view()
                .live_node(node)
                .and_then(|live| live.state().taffy_node)
                .map(|taffy| self.layout_tree.layout(taffy))
        })
    }
}

impl<'a> MountedDom<'a> {
    /// Whether `idx` is a popup root: a node the layer projects rather than one
    /// its author's flow places.
    ///
    /// The walks that draw and hit-test the document skip these and run them
    /// afterwards, which is what puts a popup over the boxes it was written
    /// among instead of among them.
    pub fn is_open_popup(self, idx: u32) -> bool {
        self.popups.is_open(idx)
    }

    /// Every open modal popup on this document, in the order they opened.
    ///
    /// Focus and the pointer both ask for the last one that is shown, so both
    /// read this backwards rather than each keeping an order of its own.
    pub(crate) fn modal_popups(self) -> impl DoubleEndedIterator<Item = u32> + 'a {
        self.popups.modals()
    }

    /// Whether every box between `idx` and the root is displayed.
    ///
    /// A popup is projected out of its author's flow and not out of the
    /// author's document: a subtree the author took away takes the popups
    /// opened inside it with it, because the walks that would have reached them
    /// stop above.
    pub fn is_displayed(self, idx: u32) -> bool {
        let mut current = Some(idx);
        while let Some(node) = current {
            if self.style(node).display == Display::None || !self.is_visible(node) {
                return false;
            }
            current = self.parent(node);
            if current.is_none() && node != self.root() {
                return false;
            }
        }
        true
    }

    /// Whether `idx` is visible to the player: every box between `idx` and the
    /// root is displayed (open runtime gate, non-`none` `display`, and not in a
    /// collapsed split pane) and `idx`'s own resolved `visibility` is `visible`.
    pub fn is_shown(self, idx: u32) -> bool {
        self.is_displayed(idx)
            && crate::systems::controls::split::shown(self, idx)
            && self.style(idx).visibility == acacia_ui_style::Visibility::Visible
    }
}

/// Repaint one popup's whole subtree.
///
/// Cached geometry is in canvas coordinates, so a popup that moved invalidates
/// every box under it and not just its own.
fn mark_subtree_repaint(state: &mut MountedUIInstance, root: u32) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        state.placements.invalidate(node);
        if let Some(mut live) = state.live_node_mut(node) {
            live.mark_local(DirtyFlags::PAINT_DIRTY);
        }
        stack.extend_from_slice(state.view().children(node));
    }
}

#[cfg(test)]
#[path = "tests/popup/mod.rs"]
mod tests;
