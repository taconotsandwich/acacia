//! What an author writes a popup as.
//!
//! A hint tooltip (`popover="hint"`), a popover menu (`popover="auto"` or
//! `"manual"`), and a dialog (`<dialog>`) are one popup manager told what a
//! popup owns while it is up, what closes it, where it goes and what brings it
//! up. Tag and attributes supply the defaults and dismissal policy; CSS anchor
//! positioning and margins supply anchor binding, side, alignment, flip
//! fallbacks and facing gap.
//!
//! `open` is the state rather than the request. The manager writes it whenever
//! a gesture, a command or a dismissal opens or closes a popup, and an author or
//! a script that writes it opens or closes the popup by saying so -- one fact
//! about one popup, readable from the document, with no second model of what is
//! up.

use acacia_ui_api::{UILengthPercentage, UILengthPercentageUnit, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
use acacia_ui_style::{InterestDelay, LengthPercentageAuto, PositionAnchor, PositionArea};

use crate::mounted::{MountedDom, MountedUIInstance};

use super::{UIPopupAnchor, UIPopupBehavior};

/// The web popover mode attribute (`""`, `"auto"`, `"manual"`, `"hint"`).
pub(crate) const POPOVER: &str = "popover";

/// The invoker attribute linking an element to a hint popover by id.
pub const INTEREST_FOR: &str = "interestfor";

/// The invoker attribute linking an interactive element to a command target by id.
pub const COMMAND_FOR: &str = "commandfor";

/// The attribute linking a target element to its context menu popover by id or `"none"`.
const CONTEXT_MENU: &str = "acacia-contextmenu";

/// What closes a dialog (or overrides closing policy on a popup): `"any"`, `"closerequest"`, `"none"`.
const CLOSED_BY: &str = "closedby";

/// Whether a popup is up.
pub(crate) const OPEN: &str = "open";

/// The advisory text an element shows in its own hint popover.
pub(crate) const TITLE: &str = "title";

/// The gap a popup keeps when it does not say: none at all.
const NO_OFFSET: UILengthPercentage = UILengthPercentage {
    value: 0.0,
    unit: UILengthPercentageUnit::Px,
};

/// How long an invoker waits before showing its hint when `interest-delay-start` is `normal`, in seconds.
const DEFAULT_TOOLTIP_DELAY_SECS: f64 = 0.5;

/// What an author wrote a popup as.
///
/// The tag/attribute is read once, to pick the defaults below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UIPopupTag {
    /// A hint shown while its invoker has interest (`popover="hint"`).
    Tooltip,
    /// An authored popover (`popover="auto"` or `popover="manual"`).
    Popover,
    /// A dialog element (`<dialog>`).
    Dialog,
}

impl UIPopupTag {
    /// Where this kind of popup goes when CSS `position-area` is unset.
    fn placement(self) -> (UIPopupSide, UIPopupAlignment) {
        match self {
            Self::Tooltip => (UIPopupSide::Top, UIPopupAlignment::Center),
            Self::Popover | Self::Dialog => (UIPopupSide::Bottom, UIPopupAlignment::Start),
        }
    }
}

/// What `node` is written as, or `None` for an element that is no popup.
pub fn tag(view: MountedDom<'_>, node: u32) -> Option<UIPopupTag> {
    if let Some(popover) = view.value(node, POPOVER) {
        return Some(if popover.trim() == "hint" {
            UIPopupTag::Tooltip
        } else {
            UIPopupTag::Popover
        });
    }
    (view.node(node).tag == "dialog").then_some(UIPopupTag::Dialog)
}

/// Whether `node` is in HTML's auto popover state: `popover` empty or `auto`
/// (HTML §6.12). Only one chain of auto popovers is open at a time.
pub(crate) fn is_auto_popover(view: MountedDom<'_>, node: u32) -> bool {
    matches!(view.value(node, POPOVER).map(str::trim), Some("" | "auto"))
}

/// Non-modal popup behavior for `node`, reading `popover`, `closedby`, and tag defaults.
pub fn behavior(view: MountedDom<'_>, node: u32) -> UIPopupBehavior {
    behavior_with_modal(view, node, false)
}

/// Modal popup behavior for `node` (`open_modal` / `TryOpenModal` / `command="show-modal"`).
pub fn modal_behavior(view: MountedDom<'_>, node: u32) -> UIPopupBehavior {
    behavior_with_modal(view, node, true)
}

fn behavior_with_modal(view: MountedDom<'_>, node: u32, modal: bool) -> UIPopupBehavior {
    if let Some((dismiss_on_click_away, dismiss_on_escape)) = closed_by(view, node) {
        return UIPopupBehavior {
            modal,
            dismiss_on_click_away,
            dismiss_on_escape,
        };
    }
    let (dismiss_on_click_away, dismiss_on_escape) = match tag(view, node) {
        Some(UIPopupTag::Popover) if is_auto_popover(view, node) => (true, true),
        Some(UIPopupTag::Popover) => (false, false),
        Some(UIPopupTag::Tooltip) => (true, true),
        Some(UIPopupTag::Dialog) => (false, modal),
        None => (true, true),
    };
    UIPopupBehavior {
        modal,
        dismiss_on_click_away,
        dismiss_on_escape,
    }
}

fn closed_by(view: MountedDom<'_>, node: u32) -> Option<(bool, bool)> {
    match view.value(node, CLOSED_BY)?.trim() {
        "any" => Some((true, true)),
        "closerequest" => Some((false, true)),
        "none" => Some((false, false)),
        _ => None,
    }
}

/// Where `node` opens, reading CSS `position-area` (with tag fallback) and facing `margin`.
pub fn placement(view: MountedDom<'_>, node: u32) -> UIPopupPlacement {
    let style = view.style(node);
    let (side, alignment) = match style.position_area {
        PositionArea::Area { side, alignment } => (side.into(), alignment.into()),
        PositionArea::None => {
            tag(view, node).map_or((UIPopupSide::Bottom, UIPopupAlignment::Start), UIPopupTag::placement)
        }
    };
    let facing = match side {
        UIPopupSide::Top => style.margin.bottom,
        UIPopupSide::Bottom => style.margin.top,
        UIPopupSide::Left => style.margin.right,
        UIPopupSide::Right => style.margin.left,
    };
    let offset = match facing {
        LengthPercentageAuto::Px(px) => UILengthPercentage::px(px),
        _ => NO_OFFSET,
    };
    UIPopupPlacement {
        side,
        alignment,
        offset,
    }
}

/// Resolves an element reference attribute (`interestfor`, `commandfor`, or `acacia-contextmenu`)
/// from `invoker` to its local DOM target.
///
/// `interestfor` and `commandfor` are HTML IDREFs: the value is the id, taken
/// as written, so `"#menu"` names an element whose id is `#menu`.
/// `acacia-contextmenu` is the engine's own and also reads a leading `#`,
/// surrounding whitespace, and `none` for no menu.
pub fn invoker_target(state: &MountedUIInstance, invoker: u32, attribute: &str) -> Option<u32> {
    let value = state.view().value(invoker, attribute)?;
    let named = if attribute == CONTEXT_MENU {
        value.trim().trim_start_matches('#')
    } else {
        value
    };
    if named.is_empty() || (attribute == CONTEXT_MENU && named == "none") {
        return None;
    }
    state.find_local_node(invoker, named)
}

/// What `node` opens against: its owning `<select>`, the element whose `title` it shows, CSS
/// `position-anchor`, or an invoker (`interestfor`, `acacia-contextmenu`, `commandfor`).
pub fn anchor(state: &MountedUIInstance, node: u32) -> Option<UIPopupAnchor> {
    let view = state.view();
    if let Some(select) = crate::systems::controls::select::popup_owner(view, node) {
        return Some(UIPopupAnchor::Element(select));
    }
    if let Some(owner) = state.tooltip_owner(node) {
        return Some(UIPopupAnchor::Element(owner));
    }
    match &view.style(node).position_anchor {
        PositionAnchor::None => return None,
        PositionAnchor::Name(name) => return find_by_anchor_name(state, node, name).map(UIPopupAnchor::Element),
        PositionAnchor::Auto => {}
    }
    // An unanchored `<dialog>` is positioned via its CSS insets and
    // `margin: auto` rather than attaching to the button that invoked
    // `command="show-modal"`.
    if tag(view, node) == Some(UIPopupTag::Dialog) && view.style(node).position_area == PositionArea::None {
        return None;
    }
    for attr in [INTEREST_FOR, CONTEXT_MENU, COMMAND_FOR] {
        for cand in view.live_nodes() {
            if invoker_target(state, cand.index(), attr) == Some(node) {
                return Some(UIPopupAnchor::Element(cand.index()));
            }
        }
    }
    None
}

/// Whether `node` is placed relative to `anchor` rather than by its own CSS
/// layout (`inset`, `margin: auto`, etc.).
///
/// Unanchored `<dialog>` elements with `position-area: none` are positioned by
/// CSS layout in the top layer; anchored dialogs (with an explicit anchor or a
/// non-`none` `position-area`) and popovers keep anchor placement.
pub(crate) fn uses_anchor_placement(view: MountedDom<'_>, node: u32, anchor: UIPopupAnchor, root: u32) -> bool {
    match tag(view, node) {
        Some(UIPopupTag::Dialog) => {
            view.style(node).position_area != PositionArea::None || anchor != UIPopupAnchor::Element(root)
        }
        Some(UIPopupTag::Popover | UIPopupTag::Tooltip) => view.style(node).position_area != PositionArea::None,
        None => true,
    }
}

/// Whether `node` is an open modal `<dialog>` that generates a `::backdrop`.
pub fn has_modal_backdrop(view: MountedDom<'_>, node: u32) -> bool {
    view.node(node).tag == "dialog" && view.popups.entry(node).is_some_and(|open| open.behavior.modal)
}

fn find_by_anchor_name(state: &MountedUIInstance, popup: u32, name: &str) -> Option<u32> {
    pick_named_anchor(state, popup, name, &|cand| cand != popup)
}

/// The element `node` resolves `name` to (CSS Anchor Positioning 1 § 2.3):
/// among the elements declaring `name` that `accept` takes, the last in tree
/// order.
pub(crate) fn pick_named_anchor(
    state: &MountedUIInstance,
    node: u32,
    name: &str,
    accept: &dyn Fn(u32) -> bool,
) -> Option<u32> {
    named_anchors(state, node, name, accept).last().copied()
}

/// Every live element that declares the anchor name `name` and that `accept`
/// takes, in tree order, as `node` looks them up: only those in `node`'s own
/// projected collection item when any of them is, so each copy of an item
/// template anchors inside its own copy.
pub(crate) fn named_anchors(
    state: &MountedUIInstance,
    node: u32,
    name: &str,
    accept: &dyn Fn(u32) -> bool,
) -> Vec<u32> {
    let view = state.view();
    let declared: Vec<u32> = crate::systems::controls::form::tree_order(view)
        .filter(|&cand| view.style(cand).anchor_name.0.iter().any(|declared| declared == name) && accept(cand))
        .collect();
    if let Some(item) = state.projected_item(node) {
        let same_item: Vec<u32> = declared
            .iter()
            .copied()
            .filter(|&cand| state.projected_item(cand) == Some(item))
            .collect();
        if !same_item.is_empty() {
            return same_item;
        }
    }
    declared
}

/// Whether `node` may flip to the opposite side when `side` lacks room in the viewport.
pub(crate) fn flips_on_side(view: MountedDom<'_>, node: u32, side: UIPopupSide) -> bool {
    let fallbacks = view.style(node).position_try_fallbacks;
    match side {
        UIPopupSide::Top | UIPopupSide::Bottom => fallbacks.flip_block,
        UIPopupSide::Left | UIPopupSide::Right => fallbacks.flip_inline,
    }
}

/// Whether `node` keeps a secondary press for itself (`acacia-contextmenu="none"`).
pub fn keeps_secondary_press(view: MountedDom<'_>, node: u32) -> bool {
    view.value(node, CONTEXT_MENU).map(str::trim) == Some("none")
}

/// The element that declares `acacia-contextmenu` pointing to `popup`, when any.
pub fn context_target(state: &MountedUIInstance, popup: u32) -> Option<u32> {
    state
        .live_nodes()
        .find_map(|cand| (invoker_target(state, cand.index(), CONTEXT_MENU) == Some(popup)).then_some(cand.index()))
}

/// Context menu popup resolved for `target` via `acacia-contextmenu`.
pub fn context_menu_target(state: &MountedUIInstance, target: u32) -> Option<u32> {
    let view = state.view();
    let mut current = Some(target);
    while let Some(node) = current {
        if view.value(node, CONTEXT_MENU).is_some() {
            if keeps_secondary_press(view, node) {
                return None;
            }
            return invoker_target(state, node, CONTEXT_MENU).filter(|&menu| tag(view, menu).is_some());
        }
        current = view.parent(node);
    }
    None
}

/// How long `invoker` is hovered before its hint shows, in seconds (`interest-delay-start`).
pub fn tooltip_delay(view: MountedDom<'_>, invoker: u32) -> f64 {
    match view.style(invoker).interest_delay_start {
        InterestDelay::Normal => DEFAULT_TOOLTIP_DELAY_SECS,
        InterestDelay::Seconds(seconds) => f64::from(seconds),
    }
}

/// How long an open hint lingers after leaving `invoker`, in seconds (`interest-delay-end`).
pub fn tooltip_end_delay(view: MountedDom<'_>, invoker: u32) -> f64 {
    match view.style(invoker).interest_delay_end {
        InterestDelay::Normal => 0.0,
        InterestDelay::Seconds(seconds) => f64::from(seconds),
    }
}

/// Whether `node` states that it is up.
pub fn is_open(view: MountedDom<'_>, node: u32) -> bool {
    view.value(node, OPEN).is_some()
}
