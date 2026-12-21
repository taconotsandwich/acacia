//! Opening and closing popups from the presentation surface.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIActionModifiers, UICommandError, UIElementId, UIPopupReason};

use super::element_of;
use crate::MountedUIInstance;
use crate::action_events::UIActionSink;
use crate::ecs_dom::UIWorldViews;
use crate::popup::UIPopupAnchor;
use crate::systems::popup::{PopupOpening, close, open_as};

pub fn try_presentation_open_popup(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
    anchor: Option<UIElementId>,
) -> Result<bool, UICommandError> {
    try_open(world, state, stream, canvas, element, anchor, false)
}

pub fn try_presentation_open_modal(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
    anchor: Option<UIElementId>,
) -> Result<bool, UICommandError> {
    try_open(world, state, stream, canvas, element, anchor, true)
}

fn try_open(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
    anchor: Option<UIElementId>,
    modal: bool,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let node = {
        let views = UIWorldViews::new(world);
        crate::systems::controls::select::popup(views.tree(state), node).unwrap_or(node)
    };
    let mut opening = if modal {
        PopupOpening::authored_modal(world, state, node, acacia_ui_api::UIPopupReason::Programmatic)
    } else {
        PopupOpening::authored(world, state, node, acacia_ui_api::UIPopupReason::Programmatic)
    };
    if let Some(anchor) = anchor {
        let anchor = element_of(world, state, anchor)?;
        opening.anchor = UIPopupAnchor::Element(anchor);
        opening.within = Some(anchor);
    }
    Ok(open_as(
        world,
        state,
        stream,
        canvas,
        node,
        opening,
        UIActionModifiers::default(),
    ))
}

pub fn try_presentation_close_popup(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let node = {
        let views = UIWorldViews::new(world);
        crate::systems::controls::select::popup(views.tree(state), node).unwrap_or(node)
    };
    Ok(close(
        world,
        state,
        stream,
        canvas,
        node,
        UIPopupReason::Programmatic,
        UIActionModifiers::default(),
    ))
}
