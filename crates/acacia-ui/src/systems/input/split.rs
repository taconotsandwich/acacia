use super::frame::{KeyboardFrame, PointerFrame};
use crate::mounted::MountedUiInstance;
use crate::systems::controls::split;
use acacia_ui_api::{UiElementId, UiPointerId};

#[derive(Clone, Copy, Debug)]
pub(crate) struct SplitGrab {
    pointer: UiPointerId,
    element: UiElementId,
    offset: f32,
}

pub(super) fn pointer(
    state: &mut MountedUiInstance,
    frame: &PointerFrame,
    target: Option<u32>,
    point: Option<[f32; 2]>,
) -> Option<(u32, f32)> {
    if frame.down.is_some() || !frame.any_held {
        state
            .split_grabs
            .retain(|grab| grab.pointer != frame.pointer);
    }
    let point = point?;
    if frame.down == Some(acacia_ui_api::UiPointerButton::Primary) {
        if let Some(owner) = target.filter(|&node| {
            split::is_split(state.view(), node)
                && !super::is_within_disabled_control(state.view(), node)
        }) {
            let coordinates = crate::systems::coordinates::absolute_node_coordinates(
                state.view(),
                &state.layout_tree,
                &state.inline_layout,
                owner,
            )?;
            let local = coordinates.transform.inverse()?.project(point)?;
            let rect = split::separator(
                state.view(),
                &state.layout_tree,
                owner,
                coordinates.border_box,
            )?;
            if local[0] >= rect[0]
                && local[0] <= rect[0] + rect[2]
                && local[1] >= rect[1]
                && local[1] <= rect[1] + rect[3]
            {
                let axis = split::axis(state.view(), owner);
                state.split_grabs.push(SplitGrab {
                    pointer: frame.pointer,
                    element: state.identify(owner),
                    offset: local[axis] - rect[axis],
                });
            }
        }
        return None;
    }
    let grab = state
        .split_grabs
        .iter()
        .find(|grab| grab.pointer == frame.pointer)
        .copied()?;
    let owner = state.resolve(grab.element).ok()?;
    if !state.view().is_displayed(owner) || super::is_within_disabled_control(state.view(), owner) {
        state
            .split_grabs
            .retain(|grab| grab.pointer != frame.pointer);
        return None;
    }
    let coordinates = crate::systems::coordinates::absolute_node_coordinates(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        owner,
    )?;
    let local = coordinates.transform.inverse()?.project(point)?;
    let [first, _] = split::panes(state.view(), owner)?;
    let first = state
        .layout_tree
        .layout(state.nodes[first as usize].taffy_node?);
    let (width, height) = state
        .layout_tree
        .content_box(state.nodes[owner as usize].taffy_node?);
    let axis = split::axis(state.view(), owner);
    let length = ([width, height][axis] - split::THICKNESS).max(0.0);
    if length <= 0.0 {
        return None;
    }
    let origin = [
        coordinates.border_box.x + first.x,
        coordinates.border_box.y + first.y,
    ][axis];
    let value = (local[axis] - grab.offset - origin) / length;
    split::set_value(state, owner, value).map(|value| (owner, value))
}

pub(super) fn keyboard(
    state: &mut MountedUiInstance,
    keyboard: &KeyboardFrame,
) -> Option<(u32, f32)> {
    let owner = state.focused_node.filter(|&node| {
        split::is_split(state.view(), node)
            && !super::is_within_disabled_control(state.view(), node)
    })?;
    let op = keyboard.slider_step?;
    let vertical = split::axis(state.view(), owner) == 1;
    if keyboard.chords.iter().any(|chord| {
        if vertical {
            matches!(chord.key.as_str(), "ArrowLeft" | "ArrowRight")
        } else {
            matches!(chord.key.as_str(), "ArrowUp" | "ArrowDown")
        }
    }) {
        return None;
    }
    let op = if vertical {
        match keyboard.navigation {
            Some(acacia_ui_api::UiFocusDirection::Down) => acacia_ui_controls::StepOp::Increment,
            Some(acacia_ui_api::UiFocusDirection::Up) => acacia_ui_controls::StepOp::Decrement,
            _ => op,
        }
    } else {
        op
    };
    let (min, max) = split::range(state, owner);
    let value = acacia_ui_controls::step_value(
        super::controls::control_value(state.view(), owner),
        min,
        max,
        op,
    );
    split::set_value(state, owner, value).map(|value| (owner, value))
}
