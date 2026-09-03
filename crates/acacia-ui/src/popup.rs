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

mod place;

use acacia_ui_api::{UiPopupPlacement, UiPopupSide};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::Display;

use crate::mounted::{MountedDom, MountedUiInstance};

pub use place::{place_popup, PlacedPopup};

/// What a popup opens against.
///
/// An element anchor is followed: the popup is placed against the box that
/// element has this frame, so an anchor that moves takes its popup with it. A
/// point is a box of no size, which is what a gesture that opened a popup where
/// the pointer was has to anchor to -- the pointer has left by the time the
/// popup is on screen, and the place it was is what the popup belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiPopupAnchor {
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
pub struct UiPopupBehavior {
    /// Whether it owns the window's pointer and keys for as long as it is up.
    /// Nothing outside a modal popup can be pointed at or focused, on its own
    /// canvas or on any other the window holds.
    pub modal: bool,
    /// Whether a press that lands away from every open popup closes it.
    pub dismiss_on_click_away: bool,
    /// Whether Escape closes it.
    pub dismiss_on_escape: bool,
}

impl UiPopupBehavior {
    /// What a menu does: it goes away when it is pressed away from or escaped,
    /// and it keeps nothing out while it is up.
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

/// One popup, while it is open.
#[derive(Clone, Copy, Debug)]
pub struct OpenPopup {
    /// The node whose subgraph the popup projects.
    pub node: u32,
    /// What the popup is placed against.
    pub anchor: UiPopupAnchor,
    /// Where it was asked to open.
    pub placement: UiPopupPlacement,
    /// What it owns while it is up, and what closes it.
    pub behavior: UiPopupBehavior,
    /// Where the last placement pass put it, or `None` before the first one
    /// has run. An unplaced popup is drawn where it was authored, which is the
    /// only answer available until a frame has measured it.
    origin: Option<[f32; 2]>,
    /// The side the last placement pass settled on.
    side: UiPopupSide,
}

impl OpenPopup {
    /// Where this popup's box sits, once a pass has placed it.
    pub fn origin(&self) -> Option<[f32; 2]> {
        self.origin
    }

    /// The side it opened on after collision handling.
    pub fn side(&self) -> UiPopupSide {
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
pub struct UiPopupLayer {
    open: Vec<OpenPopup>,
}

impl UiPopupLayer {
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
    pub fn behavior(&self, node: u32) -> Option<UiPopupBehavior> {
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

    /// Where `node`'s box sits while it is a placed popup.
    ///
    /// This is the one question the coordinate pass asks, and it answers
    /// `None` for every node that is not one -- which is nearly all of them --
    /// so an ordinary box costs a lookup and nothing else.
    pub(crate) fn origin(&self, node: u32) -> Option<[f32; 2]> {
        self.entry(node).and_then(OpenPopup::origin)
    }

    /// Record where a placement pass put `node`, and report whether that moved
    /// it. A popup that did not move keeps its cached geometry.
    fn place(&mut self, node: u32, placed: PlacedPopup) -> bool {
        let Some(popup) = self.open.iter_mut().find(|popup| popup.node == node) else {
            return false;
        };
        let moved = popup.origin != Some(placed.origin);
        popup.origin = Some(placed.origin);
        popup.side = placed.side;
        moved
    }
}

impl MountedUiInstance {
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
        anchor: UiPopupAnchor,
        placement: UiPopupPlacement,
        behavior: UiPopupBehavior,
    ) -> bool {
        if node as usize >= self.nodes.len() {
            return false;
        }
        if let Some(popup) = self.popups.open.iter_mut().find(|open| open.node == node) {
            let moved = popup.anchor != anchor || popup.placement != placement;
            let changed = moved || popup.behavior != behavior;
            popup.anchor = anchor;
            popup.placement = placement;
            popup.behavior = behavior;
            if moved {
                popup.origin = None;
            }
            return changed;
        }
        self.popups.open.push(OpenPopup {
            node,
            anchor,
            placement,
            behavior,
            origin: None,
            side: placement.side,
        });
        // Being projected is a used-value change -- the box leaves its
        // author's flow -- so the style pass has to say it again, and what it
        // says lays the document out and paints it once more.
        self.mark_dirty(node, DirtyFlags::all());
        true
    }

    /// Close the popup on `node`, and report whether one was open.
    pub fn close_popup(&mut self, node: u32) -> bool {
        let Some(index) = self.popups.open.iter().position(|open| open.node == node) else {
            return false;
        };
        self.popups.open.remove(index);
        self.mark_dirty(node, DirtyFlags::all());
        mark_subtree_repaint(self, node);
        true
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
        let viewport = self.last_layout_size.unwrap_or(self.reference_resolution);
        let popups: Vec<OpenPopup> = self.popups.open.clone();
        for popup in popups {
            let Some(size) = self.popup_box_size(popup.node) else {
                continue;
            };
            let anchor = match popup.anchor {
                UiPopupAnchor::Element(node) => {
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
                UiPopupAnchor::Point([x, y]) => [x, y, 0.0, 0.0],
            };
            let placed = place_popup(anchor, size, viewport, popup.placement);
            if self.popups.place(popup.node, placed) {
                mark_subtree_repaint(self, popup.node);
            }
        }
    }

    /// The box layout gave one popup's own node, which is what a placement is
    /// measured with.
    fn popup_box_size(&self, node: u32) -> Option<[f32; 2]> {
        let layout = self.inline_layout.node_box(node).or_else(|| {
            self.nodes[node as usize]
                .taffy_node
                .map(|taffy| self.layout_tree.layout(taffy))
        })?;
        Some([layout.width, layout.height])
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
    pub(crate) fn is_displayed(self, idx: u32) -> bool {
        let mut current = Some(idx);
        while let Some(node) = current {
            if self.style(node).display == Display::None {
                return false;
            }
            current = self.parent(node);
        }
        true
    }
}

/// Repaint one popup's whole subtree.
///
/// Cached geometry is in canvas coordinates, so a popup that moved invalidates
/// every box under it and not just its own.
fn mark_subtree_repaint(state: &mut MountedUiInstance, root: u32) {
    let (dom, nodes) = state.split_mut();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        nodes[node as usize].mark(DirtyFlags::PAINT_DIRTY);
        stack.extend_from_slice(&dom.nodes[node as usize].children);
    }
}

#[cfg(test)]
#[path = "tests/popup/mod.rs"]
mod tests;
