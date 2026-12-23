//! What an author writes a popup as.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UILengthPercentage, UILengthPercentageUnit, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
use acacia_ui_style::{InterestDelay, LengthPercentageAuto, PositionAnchor, PositionArea};

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;

use super::{UIPopupAnchor, UIPopupBehavior};

pub(crate) const POPOVER: &str = "popover";
pub const INTEREST_FOR: &str = "interestfor";
pub const COMMAND_FOR: &str = "commandfor";
const CONTEXT_MENU: &str = "acacia-contextmenu";
const CLOSED_BY: &str = "closedby";
pub(crate) const OPEN: &str = "open";
pub(crate) const TITLE: &str = "title";

const NO_OFFSET: UILengthPercentage = UILengthPercentage {
    value: 0.0,
    unit: UILengthPercentageUnit::Px,
};

const DEFAULT_TOOLTIP_DELAY_SECS: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UIPopupTag {
    Tooltip,
    Popover,
    Dialog,
}

impl UIPopupTag {
    fn placement(self) -> (UIPopupSide, UIPopupAlignment) {
        match self {
            Self::Tooltip => (UIPopupSide::Top, UIPopupAlignment::Center),
            Self::Popover | Self::Dialog => (UIPopupSide::Bottom, UIPopupAlignment::Start),
        }
    }
}

pub fn tag(view: UITreeView<'_, '_>, node: Entity) -> Option<UIPopupTag> {
    if let Some(popover) = view.value(node, POPOVER) {
        return Some(if popover.trim() == "hint" {
            UIPopupTag::Tooltip
        } else {
            UIPopupTag::Popover
        });
    }
    (view.tag(node) == "dialog").then_some(UIPopupTag::Dialog)
}

pub(crate) fn is_auto_popover(view: UITreeView<'_, '_>, node: Entity) -> bool {
    matches!(view.value(node, POPOVER).map(str::trim), Some("" | "auto"))
}

/// How `node` behaves by its kind when it opens, whatever its `closedby`.
pub fn behavior(view: UITreeView<'_, '_>, node: Entity) -> UIPopupBehavior {
    behavior_with_modal(view, node, false)
}

/// [`behavior`] of `node` opened as a modal popup.
pub fn modal_behavior(view: UITreeView<'_, '_>, node: Entity) -> UIPopupBehavior {
    behavior_with_modal(view, node, true)
}

fn behavior_with_modal(view: UITreeView<'_, '_>, node: Entity, modal: bool) -> UIPopupBehavior {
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

/// `behavior` closed by what `node`'s `closedby` states, when it states one.
/// It is read when something asks the popup to close, so a change takes effect
/// while the popup is up (HTML §4.11.4, the computed closed-by state).
pub fn closed_by(view: UITreeView<'_, '_>, node: Entity, behavior: UIPopupBehavior) -> UIPopupBehavior {
    let (dismiss_on_click_away, dismiss_on_escape) = match view.value(node, CLOSED_BY).map(str::trim) {
        Some("any") => (true, true),
        Some("closerequest") => (false, true),
        Some("none") => (false, false),
        _ => return behavior,
    };
    UIPopupBehavior {
        modal: behavior.modal,
        dismiss_on_click_away,
        dismiss_on_escape,
    }
}

pub fn placement(view: UITreeView<'_, '_>, node: Entity) -> UIPopupPlacement {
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

pub fn invoker_target(world: &World, state: &MountedUIInstance, invoker: Entity, attribute: &str) -> Option<Entity> {
    let views = UIWorldViews::new(world);
    invoker_target_in_view(world, views.tree(state), state, invoker, attribute)
}

fn invoker_target_in_view(
    world: &World,
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    invoker: Entity,
    attribute: &str,
) -> Option<Entity> {
    let value = view.value(invoker, attribute)?;
    let named = if attribute == CONTEXT_MENU {
        value.trim().trim_start_matches('#')
    } else {
        value
    };
    if named.is_empty() || (attribute == CONTEXT_MENU && named == "none") {
        return None;
    }
    state.find_local_node(world, invoker, named)
}

pub fn anchor(world: &World, state: &MountedUIInstance, node: Entity) -> Option<UIPopupAnchor> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    if let Some(select) = crate::systems::controls::select::popup_owner(view, node) {
        return Some(UIPopupAnchor::Element(select));
    }
    if let Some(owner) = view.tooltip_owner(node) {
        return Some(UIPopupAnchor::Element(owner));
    }
    match &view.style(node).position_anchor {
        PositionAnchor::None => return None,
        PositionAnchor::Name(name) => return find_by_anchor_name(view, state, node, name).map(UIPopupAnchor::Element),
        PositionAnchor::Auto => {}
    }
    if tag(view, node) == Some(UIPopupTag::Dialog) && view.style(node).position_area == PositionArea::None {
        return None;
    }
    for attr in [INTEREST_FOR, CONTEXT_MENU, COMMAND_FOR] {
        for cand in view.pre_order() {
            if invoker_target_in_view(world, view, state, cand, attr) == Some(node) {
                return Some(UIPopupAnchor::Element(cand));
            }
        }
    }
    None
}

pub(crate) fn uses_anchor_placement(
    view: UITreeView<'_, '_>,
    node: Entity,
    anchor: UIPopupAnchor,
    root: Entity,
) -> bool {
    match tag(view, node) {
        Some(UIPopupTag::Dialog) => {
            view.style(node).position_area != PositionArea::None || anchor != UIPopupAnchor::Element(root)
        }
        Some(UIPopupTag::Popover | UIPopupTag::Tooltip) => view.style(node).position_area != PositionArea::None,
        None => true,
    }
}

pub fn has_modal_backdrop(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.tag(node) == "dialog" && view.popups.entry(node).is_some_and(|open| open.behavior.modal)
}

fn find_by_anchor_name(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    popup: Entity,
    name: &str,
) -> Option<Entity> {
    pick_named_anchor(view, state, popup, name, &|cand| cand != popup)
}

pub(crate) fn pick_named_anchor(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    name: &str,
    accept: &dyn Fn(Entity) -> bool,
) -> Option<Entity> {
    named_anchors(view, state, node, name, accept).last().copied()
}

pub(crate) fn named_anchors(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    name: &str,
    accept: &dyn Fn(Entity) -> bool,
) -> Vec<Entity> {
    let declared: Vec<Entity> = crate::systems::controls::form::tree_order(view)
        .filter(|&cand| view.style(cand).anchor_name.0.iter().any(|declared| declared == name) && accept(cand))
        .collect();
    if let Some(item) = state.projected_item(node) {
        let same_item: Vec<Entity> = declared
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

pub(crate) fn flips_on_side(view: UITreeView<'_, '_>, node: Entity, side: UIPopupSide) -> bool {
    let fallbacks = view.style(node).position_try_fallbacks;
    match side {
        UIPopupSide::Top | UIPopupSide::Bottom => fallbacks.flip_block,
        UIPopupSide::Left | UIPopupSide::Right => fallbacks.flip_inline,
    }
}

pub fn keeps_secondary_press(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.value(node, CONTEXT_MENU).map(str::trim) == Some("none")
}

pub fn context_target(world: &World, state: &MountedUIInstance, popup: Entity) -> Option<Entity> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    view.pre_order()
        .find(|&cand| invoker_target_in_view(world, view, state, cand, CONTEXT_MENU) == Some(popup))
}

pub fn context_menu_target(world: &World, state: &MountedUIInstance, target: Entity) -> Option<Entity> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let mut current = Some(target);
    while let Some(node) = current {
        if view.value(node, CONTEXT_MENU).is_some() {
            if keeps_secondary_press(view, node) {
                return None;
            }
            return invoker_target_in_view(world, view, state, node, CONTEXT_MENU)
                .filter(|&menu| tag(view, menu).is_some());
        }
        current = view.parent(node);
    }
    None
}

pub fn tooltip_delay(view: UITreeView<'_, '_>, invoker: Entity) -> f64 {
    match view.style(invoker).interest_delay_start {
        InterestDelay::Normal => DEFAULT_TOOLTIP_DELAY_SECS,
        InterestDelay::Seconds(seconds) => f64::from(seconds),
    }
}

pub fn tooltip_end_delay(view: UITreeView<'_, '_>, invoker: Entity) -> f64 {
    match view.style(invoker).interest_delay_end {
        InterestDelay::Normal => 0.0,
        InterestDelay::Seconds(seconds) => f64::from(seconds),
    }
}

pub fn is_open(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.value(node, OPEN).is_some()
}
