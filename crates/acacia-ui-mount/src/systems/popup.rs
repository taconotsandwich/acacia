//! The passes that keep the popup layer saying what the document says, and put
//! every open popup where it belongs.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::entity_to_u64;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIActionPopup, UIEventId, UIEventPhase, UIPopupPlacement, UIPopupReason,
};

use crate::action_events::UIActionSink;
use crate::ecs_dom::{UIWorldViews, collect_pre_order, ui_parent};
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::popup::{UIPopupAnchor, UIPopupBehavior, authored};

use super::{UIActionSource, push_ui_event};

/// Open and close the popups the document says are open or closed.
pub fn ui_popup_state_system(world: &mut World) {
    if world.resources().contains::<acacia_events::EngineEventQueue>() {
        world.resource_scope::<acacia_events::EngineEventQueue, _>(|world, mut queue| {
            let mut stream = UIActionSink::new(&mut queue);
            UIDocumentStore::for_each_instance_mut(world, |world, canvas, state| {
                reconcile(world, state, Some(&mut stream), canvas);
            });
        });
    } else {
        UIDocumentStore::for_each_instance_mut(world, |world, canvas, state| {
            reconcile(world, state, None, canvas);
        });
    }
}

/// Place the open popups of every canvas.
pub fn ui_popup_placement_system(world: &mut World) {
    UIDocumentStore::for_each_instance_mut(world, |world, _canvas, state| {
        state.place_open_popups(world);
    });
    super::focus::settle::settle_focus_after_layout(world);
}

/// Bring one canvas's layer into line with what its popup elements say, and
/// show each of them exactly while it is up.
fn reconcile(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
) {
    let mut nodes = collect_pre_order(world, state.root()).into_iter();
    // Opening or closing a popup can change the ones after it, so each change
    // is followed by a fresh look at the rest.
    while let Some((node, opens)) = next_change(world, state, &mut nodes) {
        if opens {
            open(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                node,
                UIActionModifiers::default(),
            );
        } else {
            close(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                node,
                UIPopupReason::Programmatic,
                UIActionModifiers::default(),
            );
        }
    }
    crate::systems::controls::panels::flush_toggle_events(world, state, stream, canvas, UIActionModifiers::default());
}

/// The next of `nodes` whose document state and popup layer disagree, and
/// whether it is to open.
fn next_change(
    world: &World,
    state: &MountedUIInstance,
    nodes: &mut impl Iterator<Item = Entity>,
) -> Option<(Entity, bool)> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    nodes.find_map(|node| {
        authored::tag(view, node)?;
        let opens = authored::is_open(view, node);
        (opens != state.popups.is_open(node)).then_some((node, opens))
    })
}

/// What one open asks for: where the popup goes, what it belongs to, why it is
/// opening, and what it owns while it is up.
#[derive(Clone, Copy)]
pub struct PopupOpening {
    /// What the popup is placed against.
    pub anchor: UIPopupAnchor,
    /// The entity it was raised from, whose innermost popup owns it.
    pub within: Option<Entity>,
    /// Why it is opening.
    pub reason: UIPopupReason,
    /// Where it opens relative to its anchor.
    pub placement: UIPopupPlacement,
    /// What it owns while it is up, and what closes it.
    pub behavior: UIPopupBehavior,
}

impl PopupOpening {
    /// What the document says about opening `node`.
    pub fn authored(world: &World, state: &MountedUIInstance, node: Entity, reason: UIPopupReason) -> Self {
        let behavior = {
            let views = UIWorldViews::new(world);
            authored::behavior(views.tree(state), node)
        };
        Self::with_behavior(world, state, node, reason, behavior)
    }

    /// What the document says about opening `node` as a modal popup.
    pub fn authored_modal(world: &World, state: &MountedUIInstance, node: Entity, reason: UIPopupReason) -> Self {
        let behavior = {
            let views = UIWorldViews::new(world);
            authored::modal_behavior(views.tree(state), node)
        };
        Self::with_behavior(world, state, node, reason, behavior)
    }

    fn with_behavior(
        world: &World,
        state: &MountedUIInstance,
        node: Entity,
        reason: UIPopupReason,
        behavior: UIPopupBehavior,
    ) -> Self {
        let anchor = authored::anchor(world, state, node).unwrap_or(UIPopupAnchor::Element(state.root()));
        let placement = {
            let views = UIWorldViews::new(world);
            authored::placement(views.tree(state), node)
        };
        Self {
            anchor,
            within: match anchor {
                UIPopupAnchor::Element(anchor) => Some(anchor),
                UIPopupAnchor::Point(_) => None,
            },
            reason,
            placement,
            behavior,
        }
    }
}

/// Open one popup the way it is written, and say that it opened.
pub fn open(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    node: Entity,
    modifiers: UIActionModifiers,
) -> bool {
    let opening = PopupOpening::authored(world, state, node, UIPopupReason::Programmatic);
    open_as(world, state, stream, canvas, node, opening, modifiers)
}

/// Open one popup as `opening` asks, and say that it opened.
pub fn open_as(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    node: Entity,
    opening: PopupOpening,
    modifiers: UIActionModifiers,
) -> bool {
    if let Some(hover) = state.tooltip_hover.as_mut().filter(|hover| hover.tooltip != node) {
        hover.dismissed = true;
        let tooltip = hover.tooltip;
        if state.popups.is_open(tooltip) {
            close(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                tooltip,
                UIPopupReason::Replaced,
                modifiers,
            );
        }
    }
    let owner = opening.within.and_then(|node| state.innermost_popup(world, node));
    let is_auto = {
        let views = UIWorldViews::new(world);
        !state.popups.is_open(node) && authored::is_auto_popover(views.tree(state), node)
    };
    if is_auto {
        hide_other_auto_popovers(world, state, stream.as_deref_mut(), canvas, node, owner, modifiers);
    }
    if !state.open_popup_owned(world, node, opening.anchor, opening.placement, opening.behavior, owner) {
        return false;
    }
    let (is_internal, reported) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let is_internal = view.tooltip_owner(node).is_some() || view.is_picker_node(node);
        let reported = crate::systems::controls::select::popup_owner(view, node).unwrap_or(node);
        (is_internal, reported)
    };
    if is_internal {
        return true;
    }
    let source = UIActionSource::new(world, state, reported);
    let element = entity_to_u64(source.node);
    push_ui_event(
        world,
        state,
        stream,
        canvas,
        source,
        state.target_window,
        UIEventId::Popup.at(UIEventPhase::Start),
        modifiers,
        UIActionPayloadData::Popup(UIActionPopup {
            popup: element,
            reason: opening.reason,
        }),
    );
    true
}

fn hide_other_auto_popovers(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    node: Entity,
    owner: Option<Entity>,
    modifiers: UIActionModifiers,
) {
    let written_in = ui_parent(world, state.root(), node).and_then(|parent| state.innermost_popup(world, parent));
    let mut ancestors = Vec::new();
    for start in [owner, written_in] {
        let mut current = start;
        while let Some(popup) = current.filter(|popup| !ancestors.contains(popup)) {
            ancestors.push(popup);
            current = state.popups.entry(popup).and_then(|open| open.owner);
        }
    }
    let others: Vec<Entity> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        state
            .popups
            .iter()
            .map(|open| open.node)
            .filter(|&open| !ancestors.contains(&open) && authored::is_auto_popover(view, open))
            .collect()
    };
    for other in others {
        if state.popups.is_open(other) {
            close(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                other,
                UIPopupReason::Replaced,
                modifiers,
            );
        }
    }
}

/// Close one popup and everything it opened, saying why each went.
pub fn close(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    node: Entity,
    reason: UIPopupReason,
    modifiers: UIActionModifiers,
) -> bool {
    let window = state.target_window;
    let sources: Vec<(Entity, UIActionSource, bool)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        state
            .popups
            .owned_by(node)
            .into_iter()
            .chain(std::iter::once(node))
            .map(|popup| {
                let is_internal = view.tooltip_owner(popup).is_some() || view.is_picker_node(popup);
                let reported = crate::systems::controls::select::popup_owner(view, popup).unwrap_or(popup);
                (popup, UIActionSource::new(world, state, reported), is_internal)
            })
            .collect()
    };
    let closed = state.close_popup_tree(world, node);
    for (popup, source, _is_internal) in sources
        .iter()
        .filter(|(popup, _, is_internal)| closed.contains(popup) && !is_internal)
    {
        let reason = if *popup == node {
            reason
        } else {
            UIPopupReason::OwnerUnmounted
        };
        push_ui_event(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            source.clone(),
            window,
            UIEventId::Popup.at(UIEventPhase::End),
            modifiers,
            UIActionPayloadData::Popup(UIActionPopup {
                popup: entity_to_u64(source.node),
                reason,
            }),
        );
    }
    crate::systems::controls::picker::closed(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        node,
        &closed,
        reason,
        modifiers,
    );
    super::focus::settle::settle_state(world, state, stream, canvas, modifiers);
    !closed.is_empty()
}
