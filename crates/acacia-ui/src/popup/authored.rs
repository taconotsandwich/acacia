//! What an author writes a popup as.
//!
//! A tooltip, a context menu and a dialog are not three things. They are one
//! manager told what a popup owns while it is up, what closes it, where it goes
//! and what brings it up, and the difference between the three is which answers
//! they start from. That is why this module reads defaults from the tag and
//! then lets the attributes say otherwise: a `dialog` that is written
//! `modal="false"` is a non-modal dialog rather than a fourth kind, and a
//! `context-menu` that dismisses on neither is a menu that stays up. Nothing
//! downstream branches on the tag again.
//!
//! `open` is the state rather than the request. The manager writes it whenever
//! a gesture, a command or a dismissal opens or closes a popup, and an author or
//! a script that writes it opens or closes the popup by saying so -- one fact
//! about one popup, readable from the document, with no second model of what is
//! up.

use acacia_ui_api::{
    UiLengthPercentage, UiLengthPercentageUnit, UiPopupAlignment, UiPopupPlacement, UiPopupSide,
};

use crate::mounted::{MountedDom, MountedUiInstance};

use super::{UiPopupAnchor, UiPopupBehavior};

/// The element a popup opens against.
const ANCHOR: &str = "popup-anchor";

/// The anchor side a popup prefers.
const PLACEMENT: &str = "popup-placement";

/// How a popup lines up along its anchor's cross axis.
const ALIGNMENT: &str = "popup-alignment";

/// The gap a popup keeps from its anchor.
const OFFSET: &str = "popup-offset";

/// Whether a popup owns the window while it is up.
const MODAL: &str = "modal";

/// Whether a press away from a popup closes it.
const DISMISS_ON_CLICK_AWAY: &str = "dismiss-on-click-away";

/// Whether Escape closes a popup.
const DISMISS_ON_ESCAPE: &str = "dismiss-on-escape";

/// How long a tooltip's anchor is hovered before the tooltip shows.
const TOOLTIP_DELAY: &str = "tooltip-delay";

/// The element a context menu is the menu of.
const CONTEXT_MENU_FOR: &str = "context-menu-for";

/// What a secondary press on an element raises. `none` keeps the press for
/// the element itself.
const CONTEXT_MENU: &str = "context-menu";

/// Whether a popup that does not fit on its side may open on the other one.
const FLIP: &str = "popup-flip";

/// Whether a popup is up.
pub(crate) const OPEN: &str = "open";

/// The gap a popup keeps when it does not say: none at all.
const NO_OFFSET: UiLengthPercentage = UiLengthPercentage {
    value: 0.0,
    unit: UiLengthPercentageUnit::Px,
};

/// How long a tooltip waits when it does not say, in seconds.
const DEFAULT_TOOLTIP_DELAY_SECS: f64 = 0.5;

/// What an author wrote a popup as.
///
/// The tag is read once, to pick the defaults below. It decides nothing else:
/// two popups written with different tags and the same attributes behave the
/// same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPopupTag {
    /// A hint shown while its anchor is hovered.
    Tooltip,
    /// A menu opened where a secondary press landed.
    ContextMenu,
    /// A window over the document that owns it while it is up.
    Dialog,
}

impl UiPopupTag {
    /// What this kind of popup owns and what closes it, before the attributes
    /// have their say. A dialog owns the window and is cancelled deliberately;
    /// the other two are light and go away as soon as they are pressed away
    /// from or escaped.
    fn behavior(self) -> UiPopupBehavior {
        match self {
            Self::Tooltip | Self::ContextMenu => UiPopupBehavior::menu(),
            Self::Dialog => UiPopupBehavior::modal(),
        }
    }

    /// Where this kind of popup goes, before the attributes have their say. A
    /// tooltip sits over the word it explains, centred on it; everything else
    /// hangs below the start edge of what opened it.
    fn placement(self) -> (UiPopupSide, UiPopupAlignment) {
        match self {
            Self::Tooltip => (UiPopupSide::Top, UiPopupAlignment::Center),
            Self::ContextMenu | Self::Dialog => (UiPopupSide::Bottom, UiPopupAlignment::Start),
        }
    }

    /// Whether this kind of popup may open on the other side when its own
    /// has no room, before the attributes have their say. A menu may not: it
    /// stays on its side and is pushed back inside the window, so a menu
    /// opened near the bottom edge lifts over the point it was opened at and
    /// a submenu at the right edge overlaps the menu it came from.
    fn flips(self) -> bool {
        self != Self::ContextMenu
    }
}

/// What `node` is written as, or `None` for an element that is no popup.
pub(crate) fn tag(view: MountedDom<'_>, node: u32) -> Option<UiPopupTag> {
    match view.node(node).tag.as_str() {
        "tooltip" => Some(UiPopupTag::Tooltip),
        "context-menu" => Some(UiPopupTag::ContextMenu),
        "dialog" => Some(UiPopupTag::Dialog),
        _ => None,
    }
}

/// What `node` owns while it is up, and what closes it: its tag's answers with
/// whatever it states itself in their place.
pub(crate) fn behavior(view: MountedDom<'_>, node: u32) -> UiPopupBehavior {
    let mut behavior = tag(view, node).map_or_else(UiPopupBehavior::menu, UiPopupTag::behavior);
    if let Some(modal) = boolean(view, node, MODAL) {
        behavior.modal = modal;
    }
    if let Some(dismiss) = boolean(view, node, DISMISS_ON_CLICK_AWAY) {
        behavior.dismiss_on_click_away = dismiss;
    }
    if let Some(dismiss) = boolean(view, node, DISMISS_ON_ESCAPE) {
        behavior.dismiss_on_escape = dismiss;
    }
    behavior
}

/// Where `node` opens: its tag's answers with whatever it states itself in
/// their place. A word outside the closed set states nothing, so a typo leaves
/// the default standing rather than putting the popup somewhere unwritten.
pub(crate) fn placement(view: MountedDom<'_>, node: u32) -> UiPopupPlacement {
    let (mut side, mut alignment) = tag(view, node)
        .map_or((UiPopupSide::Bottom, UiPopupAlignment::Start), |tag| {
            tag.placement()
        });
    if let Some(stated) = view.value(node, PLACEMENT).and_then(popup_side) {
        side = stated;
    }
    if let Some(stated) = view.value(node, ALIGNMENT).and_then(popup_alignment) {
        alignment = stated;
    }
    UiPopupPlacement {
        side,
        alignment,
        offset: view
            .value(node, OFFSET)
            .and_then(popup_offset)
            .unwrap_or(NO_OFFSET),
    }
}

/// What `node` opens against: the element it names, or the element it is the
/// context menu of. A tooltip that names neither explains the element it is
/// written in, so a control carries its hint inside itself and a template
/// stamps the two out together. Any other popup that names neither has no
/// anchor of its own and is placed against whatever opened it.
pub(crate) fn anchor(state: &MountedUiInstance, node: u32) -> Option<UiPopupAnchor> {
    let view = state.view();
    if let Some(select) = crate::systems::controls::select::popup_owner(view, node) {
        return Some(UiPopupAnchor::Element(select));
    }
    let named = view
        .value(node, ANCHOR)
        .or_else(|| view.value(node, CONTEXT_MENU_FOR))
        .map(|named| named.trim().trim_start_matches('#'))
        .filter(|named| !named.is_empty());
    let Some(named) = named else {
        return (tag(view, node) == Some(UiPopupTag::Tooltip))
            .then(|| view.parent(node))
            .flatten()
            .map(UiPopupAnchor::Element);
    };
    state
        .find_local_node(node, named)
        .map(UiPopupAnchor::Element)
}

/// Whether `node` may open on the side opposite the one it prefers when it
/// does not fit there: its tag's answer unless it says otherwise. One that may
/// not stays on its side and is only shifted to stay inside the viewport.
pub(crate) fn flips(view: MountedDom<'_>, node: u32) -> bool {
    boolean(view, node, FLIP).unwrap_or_else(|| tag(view, node).is_none_or(UiPopupTag::flips))
}

/// Whether `node` keeps a secondary press for itself, so a press on it opens
/// no context menu of an element around it, the way a control that takes
/// every button answers that press itself.
pub(crate) fn keeps_secondary_press(view: MountedDom<'_>, node: u32) -> bool {
    view.value(node, CONTEXT_MENU).map(str::trim) == Some("none")
}

/// The element `node` is the context menu of, when it is one.
pub(crate) fn context_target(state: &MountedUiInstance, node: u32) -> Option<u32> {
    let named = state.view().value(node, CONTEXT_MENU_FOR)?;
    state.find_local_node(node, named.trim().trim_start_matches('#'))
}

/// How long `node`'s anchor is hovered before it shows, in seconds. The
/// attribute is written in milliseconds, which is the unit a person reaches for
/// when they are describing a wait.
pub(crate) fn tooltip_delay(view: MountedDom<'_>, node: u32) -> f64 {
    view.value(node, TOOLTIP_DELAY)
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|delay| delay.is_finite() && *delay >= 0.0)
        .map_or(DEFAULT_TOOLTIP_DELAY_SECS, |delay| delay / 1000.0)
}

/// Whether `node` states that it is up.
pub(crate) fn is_open(view: MountedDom<'_>, node: u32) -> bool {
    boolean(view, node, OPEN).unwrap_or(false)
}

/// Whether `node` states a boolean attribute. A bare attribute is on, the way
/// `disabled` is, and only an explicit `false` turns one off.
fn boolean(view: MountedDom<'_>, node: u32, name: &str) -> Option<bool> {
    Some(view.value(node, name)?.trim() != "false")
}

/// The side `value` names, or `None` for a word the closed set does not hold.
fn popup_side(value: &str) -> Option<UiPopupSide> {
    match value.trim() {
        "top" => Some(UiPopupSide::Top),
        "right" => Some(UiPopupSide::Right),
        "bottom" => Some(UiPopupSide::Bottom),
        "left" => Some(UiPopupSide::Left),
        _ => None,
    }
}

/// The alignment `value` names, or `None` for a word the closed set does not
/// hold.
fn popup_alignment(value: &str) -> Option<UiPopupAlignment> {
    match value.trim() {
        "start" => Some(UiPopupAlignment::Start),
        "center" => Some(UiPopupAlignment::Center),
        "end" => Some(UiPopupAlignment::End),
        _ => None,
    }
}

/// The gap `value` names: a number, in pixels unless it is written as a
/// percentage of the anchor's own extent along the side the popup opens on. A
/// bare number is pixels, which is what an author who wrote one meant.
fn popup_offset(value: &str) -> Option<UiLengthPercentage> {
    let value = value.trim();
    let (number, unit) = match value.strip_suffix('%') {
        Some(number) => (number, UiLengthPercentageUnit::Percent),
        None => (
            value.strip_suffix("px").unwrap_or(value),
            UiLengthPercentageUnit::Px,
        ),
    };
    let value: f32 = number.trim().parse().ok()?;
    value
        .is_finite()
        .then_some(UiLengthPercentage { value, unit })
}
