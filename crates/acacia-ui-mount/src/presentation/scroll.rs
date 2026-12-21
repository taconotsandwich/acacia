//! Bringing an element into view from outside the frame.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIActionModifiers, UICommandError, UIElementId, UIScrollAlignment};

use super::element_of;
use crate::MountedUIInstance;
use crate::action_events::UIActionSink;
use crate::systems::push_scroll;

pub fn try_presentation_set_scroll_offset(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
    offset: [f32; 2],
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    if !offset.iter().all(|value| value.is_finite()) {
        return Err(UICommandError::WrongValueKind);
    }
    let intent = crate::systems::scroll::snap::SnapIntent::ReSnap;
    let Some(advance) = crate::systems::scroll::navigate_scroll(world, state, node, offset, intent) else {
        return Ok(false);
    };
    if let crate::systems::scroll::ScrollAdvance::Moved(delta) = advance {
        let window = state.target_window;
        push_scroll(
            world,
            stream,
            canvas,
            state,
            node,
            window,
            UIActionModifiers::EMPTY,
            delta,
        );
    }
    Ok(true)
}

pub fn try_presentation_scroll_into_view(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
    block: UIScrollAlignment,
    inline: UIScrollAlignment,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let window = state.target_window;
    let (moved, any_changed) = crate::systems::scroll::into_view(world, state, node, block, inline);
    for &(node, delta) in &moved {
        push_scroll(
            world,
            stream.as_deref_mut(),
            canvas,
            state,
            node,
            window,
            UIActionModifiers::EMPTY,
            delta,
        );
    }
    Ok(any_changed)
}
