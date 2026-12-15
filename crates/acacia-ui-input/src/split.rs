use super::{UiInputKeyStep, UiInputPointerFrame, step_op_from_port};
use acacia_ui_mount::mounted::MountedUIInstance;
use acacia_ui_mount::mounted::interaction::SplitGrab;
use acacia_ui_mount::systems::controls::split;

pub(super) enum SplitPointerEvent {
    Drag(u32, f32),
    Commit(u32, f32),
}

pub(super) fn pointer(
    state: &mut MountedUIInstance,
    frame: &UiInputPointerFrame,
    target: Option<u32>,
    point: Option<[f32; 2]>,
) -> Option<SplitPointerEvent> {
    if frame.down.is_some() || !frame.any_held {
        let mut released_grab = None;
        state.split_grabs.retain(|grab| {
            if grab.pointer != frame.pointer {
                return true;
            }
            // A cancelled press lets go of the handle without committing.
            if !frame.any_held && frame.down.is_none() && frame.cancel.is_none() {
                released_grab = Some(*grab);
            }
            false
        });
        if let Some(grab) = released_grab
            && let Ok(owner) = state.resolve(grab.element)
        {
            let current = super::controls::control_value(state.view(), owner);
            if current != grab.initial_value {
                return Some(SplitPointerEvent::Commit(owner, current));
            }
        }
    }
    let point = point?;
    if frame.down == Some(acacia_ui_api::UiPointerButton::Primary) {
        if let Some(owner) = target.filter(|&node| {
            split::is_split(state.view(), node) && !super::is_within_disabled_control(state.view(), node)
        }) {
            let coordinates = acacia_ui_mount::systems::coordinates::absolute_node_coordinates(
                state.view(),
                &state.layout_tree,
                &state.inline_layout,
                owner,
            )?;
            let local = coordinates.transform.inverse()?.project(point)?;
            let rect = split::separator(state.view(), &state.layout_tree, owner, coordinates.border_box)?;
            if local[0] >= rect[0]
                && local[0] <= rect[0] + rect[2]
                && local[1] >= rect[1]
                && local[1] <= rect[1] + rect[3]
            {
                let axis = split::axis(state.view(), owner);
                let initial_value = super::controls::control_value(state.view(), owner);
                state.split_grabs.push(SplitGrab {
                    pointer: frame.pointer,
                    element: state.identify(owner),
                    offset: local[axis] - rect[axis],
                    initial_value,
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
        state.split_grabs.retain(|grab| grab.pointer != frame.pointer);
        return None;
    }
    let coordinates = acacia_ui_mount::systems::coordinates::absolute_node_coordinates(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        owner,
    )?;
    let local = coordinates.transform.inverse()?.project(point)?;
    let [first, _] = split::panes(state.view(), owner)?;
    let first_taffy = state.view().live_node(first)?.state().taffy_node?;
    let owner_taffy = state.view().live_node(owner)?.state().taffy_node?;
    let first = state.layout_tree.layout(first_taffy);
    let (width, height) = state.layout_tree.content_box(owner_taffy);
    let axis = split::axis(state.view(), owner);
    let length = ([width, height][axis] - split::THICKNESS).max(0.0);
    if length <= 0.0 {
        return None;
    }
    let origin = [coordinates.border_box.x + first.x, coordinates.border_box.y + first.y][axis];
    let value = (local[axis] - grab.offset - origin) / length;
    split::set_value(state, owner, value).map(|value| SplitPointerEvent::Drag(owner, value))
}

pub(super) fn keyboard(state: &mut MountedUIInstance, keyboard: &UiInputKeyStep) -> Option<(u32, f32)> {
    let owner = state.focused_node.filter(|&node| {
        split::is_split(state.view(), node) && !super::is_within_disabled_control(state.view(), node)
    })?;
    let op = keyboard.step.map(step_op_from_port)?;
    let vertical = split::axis(state.view(), owner) == 1;
    if vertical
        && matches!(
            keyboard.navigation,
            Some(acacia_ui_api::UiFocusDirection::Left | acacia_ui_api::UiFocusDirection::Right)
        )
    {
        return None;
    }
    if !vertical
        && matches!(
            keyboard.navigation,
            Some(acacia_ui_api::UiFocusDirection::Up | acacia_ui_api::UiFocusDirection::Down)
        )
    {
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
    let value = acacia_ui_controls::step_value(super::controls::control_value(state.view(), owner), min, max, None, op);
    split::set_value(state, owner, value).map(|value| (owner, value))
}
