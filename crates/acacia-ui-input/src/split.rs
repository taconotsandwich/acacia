use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_mount::ecs_dom::UIWorldViews;
use acacia_ui_mount::mounted::MountedUIInstance;
use acacia_ui_mount::mounted::interaction::SplitGrab;
use acacia_ui_mount::systems::controls::split;

use super::{UIInputKeyStep, UIInputPointerFrame, step_op_from_port};

pub(super) enum SplitPointerEvent {
    Drag(Entity, f32),
    Commit(Entity, f32),
}

pub(super) fn pointer(
    world: &mut World,
    state: &mut MountedUIInstance,
    frame: &UIInputPointerFrame,
    target: Option<Entity>,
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
            && let Ok(owner) = state.resolve(world, grab.element)
        {
            let current = {
                let views = UIWorldViews::new(world);
                super::controls::control_value(views.tree(state), owner)
            };
            if current != grab.initial_value {
                return Some(SplitPointerEvent::Commit(owner, current));
            }
        }
    }
    let point = point?;
    if frame.down == Some(acacia_ui_api::UIPointerButton::Primary) {
        let grabbed = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            target
                .filter(|&node| split::is_split(view, node) && !super::is_within_disabled_control(view, node))
                .and_then(|owner| {
                    let coordinates = acacia_ui_mount::systems::coordinates::absolute_node_coordinates(
                        view,
                        &state.layout_tree,
                        &state.inline_layout,
                        owner,
                    )?;
                    let local = coordinates.transform.inverse()?.project(point)?;
                    let rect = split::separator(view, &state.layout_tree, owner, coordinates.border_box)?;
                    if local[0] >= rect[0]
                        && local[0] <= rect[0] + rect[2]
                        && local[1] >= rect[1]
                        && local[1] <= rect[1] + rect[3]
                    {
                        let axis = split::axis(view, owner);
                        let initial_value = super::controls::control_value(view, owner);
                        Some(SplitGrab {
                            pointer: frame.pointer,
                            element: owner,
                            offset: local[axis] - rect[axis],
                            initial_value,
                        })
                    } else {
                        None
                    }
                })
        };
        if let Some(grab) = grabbed {
            state.split_grabs.push(grab);
        }
        return None;
    }
    let grab = state
        .split_grabs
        .iter()
        .find(|grab| grab.pointer == frame.pointer)
        .copied()?;
    let owner = state.resolve(world, grab.element).ok()?;
    let (active, value) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        if !view.is_displayed(owner) || super::is_within_disabled_control(view, owner) {
            (false, None)
        } else {
            let value = (|| {
                let coordinates = acacia_ui_mount::systems::coordinates::absolute_node_coordinates(
                    view,
                    &state.layout_tree,
                    &state.inline_layout,
                    owner,
                )?;
                let local = coordinates.transform.inverse()?.project(point)?;
                let [first, _] = split::panes(view, owner)?;
                let first_taffy = view.taffy_node(first)?;
                let owner_taffy = view.taffy_node(owner)?;
                let first = state.layout_tree.layout(first_taffy);
                let (width, height) = state.layout_tree.content_box(owner_taffy);
                let axis = split::axis(view, owner);
                let total = [width, height][axis];
                let style = view.style(owner);
                let gap = if axis == 0 { style.column_gap } else { style.row_gap }.resolve(total);
                let thickness = if gap.is_finite() && gap > 0.0 {
                    gap
                } else {
                    split::THICKNESS
                };
                let length = (total - thickness).max(0.0);
                if length <= 0.0 {
                    return None;
                }
                let origin = [
                    coordinates.border_box.x() + first.x(),
                    coordinates.border_box.y() + first.y(),
                ][axis];
                Some((local[axis] - grab.offset - origin) / length)
            })();
            (true, value)
        }
    };
    if !active {
        state.split_grabs.retain(|grab| grab.pointer != frame.pointer);
        return None;
    }
    split::set_value(world, state, owner, value?).map(|value| SplitPointerEvent::Drag(owner, value))
}

pub(super) fn keyboard(
    world: &mut World,
    state: &mut MountedUIInstance,
    keyboard: &UIInputKeyStep,
) -> Option<(Entity, f32)> {
    let op = keyboard.step.map(step_op_from_port)?;
    let (owner, value) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let owner = state
            .focused_node
            .filter(|&node| split::is_split(view, node) && !super::is_within_disabled_control(view, node))?;
        let vertical = split::axis(view, owner) == 1;
        if vertical
            && matches!(
                keyboard.navigation,
                Some(acacia_ui_api::UIFocusDirection::Left | acacia_ui_api::UIFocusDirection::Right)
            )
        {
            return None;
        }
        if !vertical
            && matches!(
                keyboard.navigation,
                Some(acacia_ui_api::UIFocusDirection::Up | acacia_ui_api::UIFocusDirection::Down)
            )
        {
            return None;
        }
        let op = if vertical {
            match keyboard.navigation {
                Some(acacia_ui_api::UIFocusDirection::Down) => acacia_ui_controls::StepOp::Increment,
                Some(acacia_ui_api::UIFocusDirection::Up) => acacia_ui_controls::StepOp::Decrement,
                _ => op,
            }
        } else {
            op
        };
        let (min, max) = split::range(world, state, owner);
        let value = acacia_ui_controls::step_value(super::controls::control_value(view, owner), min, max, None, op);
        (owner, value)
    };
    split::set_value(world, state, owner, value).map(|value| (owner, value))
}
