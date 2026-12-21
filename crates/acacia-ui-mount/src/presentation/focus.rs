//! Where keyboard focus is, and moving it.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIActionModifiers, UICommandError, UIElementId, UIFocusDirection};

use super::{element_of, element_owner};
use crate::action_events::{UIActionSink, UIActionSource};
use crate::ecs_dom::{UIWorldViews, ui_parent};
use crate::systems::UIFocusModality;
use crate::systems::focus::order::focus_step;
use crate::systems::focus::{focus_target, push_focus_change, seat_focus};
use crate::{MountedUIInstance, UIDocumentStore};

/// Whether `element` contains UI focus, including canvases mounted inside it.
pub fn presentation_focus_within(
    world: &World,
    store: &UIDocumentStore,
    element: UIElementId,
) -> Result<bool, UICommandError> {
    element_owner(world, store, element)?;
    Ok(focus_paths(world, store).iter().any(|path| path.contains(element)))
}

pub struct FocusPath {
    pub focused: UIElementId,
    ancestors: Vec<(Entity, UIElementId)>,
}

impl FocusPath {
    pub fn contains(&self, element: UIElementId) -> bool {
        self.ancestors.iter().any(|(_, ancestor)| *ancestor == element)
    }

    pub fn contains_canvas(&self, canvas: Entity) -> bool {
        self.ancestors.iter().any(|(owner, _)| *owner == canvas)
    }
}

/// The composed ancestry of each focused control.
pub fn focus_paths(world: &World, store: &UIDocumentStore) -> Vec<FocusPath> {
    store
        .iter()
        .filter_map(|(&canvas, state)| {
            let mut node = state.focused_node?;
            let focused = state.identify(node);
            let mut canvas = canvas;
            let mut ancestors = Vec::new();
            let mut visited = Vec::new();
            loop {
                if visited.contains(&canvas) {
                    break;
                }
                visited.push(canvas);
                let state = store.get(canvas)?;
                loop {
                    ancestors.push((canvas, state.identify(node)));
                    let Some(parent) = ui_parent(world, state.root(), node) else {
                        break;
                    };
                    node = parent;
                }
                let Some(mount) = state.mount.filter(|mount| mount.placement.is_some()) else {
                    break;
                };
                let Some(host) = store.get(mount.target.host) else {
                    break;
                };
                let Ok(host_node) = host.resolve(world, mount.target.element) else {
                    break;
                };
                canvas = mount.target.host;
                node = host_node;
            }
            Some(FocusPath { focused, ancestors })
        })
        .collect()
}

pub fn try_presentation_focus(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    crate::systems::style::settle_pending_styles(world, state);
    let target = {
        let views = UIWorldViews::new(world);
        focus_target(views.tree(state), node).ok_or(UICommandError::PropertyNotWritable)?
    };
    Ok(seat(world, state, stream, canvas, Some(target)))
}

pub fn clear_presentation_focus(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
) -> bool {
    seat(world, state, stream, canvas, None)
}

pub fn move_presentation_focus(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    direction: UIFocusDirection,
) -> Option<UIElementId> {
    crate::systems::style::settle_pending_styles(world, state);
    let previous = state.focused_node.map(|node| UIActionSource::new(world, state, node));
    let target = crate::systems::focus::order::collection_focus_step(world, state, direction)
        .unwrap_or_else(|| focus_step(world, state, direction))?;
    seat_focus(world, state, Some(target), UIFocusModality::Programmatic);
    let next = UIActionSource::new(world, state, target);
    let element = next.element;
    if previous.as_ref().map(|source| source.element) == Some(element) {
        return None;
    }
    let mut stream = stream;
    crate::systems::focus::flush_field_commit(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        state.target_window,
        UIActionModifiers::EMPTY,
    );
    push_focus_change(
        world,
        state,
        stream,
        canvas,
        state.target_window,
        UIActionModifiers::EMPTY,
        previous,
        Some(next),
    );
    Some(element)
}

fn seat(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    target: Option<Entity>,
) -> bool {
    let Some(previous) = seat_focus(world, state, target, UIFocusModality::Programmatic) else {
        return false;
    };
    let window = state.target_window;
    crate::systems::focus::flush_field_commit(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        window,
        UIActionModifiers::EMPTY,
    );
    push_focus_change(
        world,
        state,
        stream,
        canvas,
        window,
        UIActionModifiers::EMPTY,
        previous.map(|node| UIActionSource::new(world, state, node)),
        target.map(|node| UIActionSource::new(world, state, node)),
    );
    true
}
