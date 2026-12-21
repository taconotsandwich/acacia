//! Defaults attached to pending events in the current input pass.

use acacia_ui_api::UIElementId;
use acacia_ui_mount::action_events::dispatch::dispatch_next;
use acacia_ui_mount::mounted::interaction::{DefaultAction, HeldDefault, PointerActivation, PreActivation};

use super::*;

pub(super) fn hold(state: &mut MountedUIInstance, event: u64, modifiers: UIActionModifiers, action: DefaultAction) {
    state.held_defaults.push(HeldDefault {
        event,
        modifiers,
        action,
    });
}

/// Hold the activation behaviour of a click at `target`, after changing the
/// checkedness of the checkbox or radio it activates as the click is
/// dispatched (HTML §4.10.5.5, legacy-pre-activation behaviour).
pub(super) fn hold_activation(
    world: &mut World,
    state: &mut MountedUIInstance,
    event: u64,
    modifiers: UIActionModifiers,
    target: Entity,
    pointer: Option<PointerActivation>,
) {
    let reaches = pointer.is_none_or(|pointer| publish::pointer_reaches_activation(world, state, target, pointer));
    let pre_activation = if reaches {
        pre_activate(world, state, target)
    } else {
        None
    };
    let target = state.identify(target);
    hold(
        state,
        event,
        modifiers,
        DefaultAction::Activate {
            target,
            pointer,
            label_click: None,
            pre_activation,
        },
    );
}

/// Check or flip the checkbox or radio a click at `target` activates,
/// remembering what it was. Anything else a click activates changes nothing
/// before its default runs.
fn pre_activate(world: &mut World, state: &mut MountedUIInstance, target: Entity) -> Option<PreActivation> {
    enum Target {
        Toggle(Entity),
        Radio { control: Entity, previous: Option<Entity> },
    }
    let resolved = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let target = controls::label::activatable_target(view, target).unwrap_or(target);
        let activatable = controls::nearest_activatable_ancestor(view, target);
        if activatable.is_some_and(|owner| is_within_disabled_control(view, owner)) {
            return None;
        }
        let control = nearest_interactive_control(view, target)?;
        if activatable.is_some_and(|owner| owner != control) {
            return None;
        }
        match control_kind(view, control) {
            Some(ControlKind::Toggle) => Some(Target::Toggle(control)),
            Some(ControlKind::Radio) => {
                let previous = controls::radio::members(view, control)
                    .into_iter()
                    .find(|&member| view.is_checked(member));
                Some(Target::Radio { control, previous })
            }
            _ => None,
        }
    }?;
    match resolved {
        Target::Toggle(control) => {
            let was_checked = state.is_checked(world, control);
            controls::toggle_checked(world, state, control);
            Some(PreActivation::Toggle {
                control: state.identify(control),
                was_checked,
            })
        }
        Target::Radio { control, previous } => {
            controls::select_radio(world, state, control)?;
            Some(PreActivation::Radio {
                control: state.identify(control),
                previous: previous.map(|node| state.identify(node)),
            })
        }
    }
}

/// Put back the checkedness a canceled click changed (HTML §4.10.5.5,
/// legacy-canceled-activation behaviour).
fn restore(world: &mut World, state: &mut MountedUIInstance, pre_activation: PreActivation) {
    match pre_activation {
        PreActivation::Toggle { control, was_checked } => {
            if let Ok(control) = state.resolve(world, control) {
                controls::set_checked(world, state, control, was_checked);
            }
        }
        PreActivation::Radio { control, previous } => match previous.and_then(|node| state.resolve(world, node).ok()) {
            Some(previous) => {
                controls::set_checked(world, state, previous, true);
            }
            None => {
                if let Ok(control) = state.resolve(world, control) {
                    controls::set_checked(world, state, control, false);
                }
            }
        },
    }
}

/// Drain listeners and their defaults while no routing resources are borrowed.
pub fn ui_event_dispatch_system(world: &mut World) {
    if drain_with_count(world, None).1 > 0
        && let Some(demand) = world.get_resource::<acacia_app::FrameDemand>()
    {
        demand.request_frame();
    }
}

pub(super) fn drain(world: &mut World, watched: Option<u64>) -> bool {
    drain_with_count(world, watched).0
}

fn drain_with_count(world: &mut World, watched: Option<u64>) -> (bool, usize) {
    let mut prevented = false;
    let mut dispatched = 0;
    while let Some((canvas, event, outcome)) = dispatch_next(world) {
        dispatched += 1;
        if watched == Some(event) {
            prevented = outcome.default_prevented;
        }
        run_pending_default(world, canvas, event, outcome.default_prevented);
        acacia_ui_mount::systems::selection_actions::flush_world(world);
    }
    (prevented, dispatched)
}

fn run_pending_default(world: &mut World, canvas: Entity, event: u64, canceled: bool) {
    if !world.is_alive(canvas) {
        return;
    }
    let has_held = world.get_resource::<UIDocumentStore>().is_some_and(|store| {
        store
            .get(canvas)
            .is_some_and(|state| state.held_defaults.iter().any(|held| held.event == event))
    });
    if !has_held {
        return;
    }
    let context = (*ui_frame_context(world)).clone();
    with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, queue| {
        with_optional_resource::<acacia_window::WindowMenus, _>(world, |world, mut menus| {
            let mut stream = queue.map(UIActionSink::new);
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                let Some(position) = state.held_defaults.iter().position(|held| held.event == event) else {
                    return;
                };
                let held = state.held_defaults.remove(position);
                let runtime_viewport = screen_camera_viewport_for_state(state, &context);
                let mut select_host = menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                    menus,
                    context: &context,
                    runtime_viewport,
                });
                run(
                    world,
                    state,
                    stream.as_mut(),
                    canvas,
                    held,
                    canceled,
                    select_host.as_mut(),
                );
            });
        });
    });
}

/// Run one held default, or undo what its click changed when it was
/// canceled. A default whose element is gone does nothing.
fn run(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    held: HeldDefault,
    canceled: bool,
    select_host: Option<&mut select::SelectMenuHost<'_>>,
) {
    let HeldDefault { modifiers, action, .. } = held;
    let window = state.target_window;
    let resolve = |world: &World, state: &MountedUIInstance, element: UIElementId| state.resolve(world, element).ok();
    match action {
        DefaultAction::Activate {
            pre_activation: Some(pre_activation),
            ..
        } if canceled => restore(world, state, pre_activation),
        _ if canceled => {}
        DefaultAction::Activate {
            target,
            pointer,
            label_click,
            pre_activation,
        } => {
            let mut stream = stream;
            let Some(target) = resolve(world, state, target) else {
                return;
            };
            if let Some(facts) = label_click {
                let control = {
                    let views = UIWorldViews::new(world);
                    controls::label::activatable_target(views.tree(state), target)
                };
                if let Some(control) = control {
                    acacia_ui_mount::systems::push_node_event(
                        world,
                        stream.as_deref_mut(),
                        state,
                        canvas,
                        control,
                        window,
                        UIEventId::Click.at(UIEventPhase::End),
                        modifiers,
                        UIActionPayloadData::Pointer(facts),
                    );
                    if let Some(event) = stream.as_deref().and_then(UIActionSink::pending_default) {
                        hold_activation(world, state, event, modifiers, target, pointer);
                        return;
                    }
                }
            }
            let pre_activated = pre_activation.is_some();
            match pointer {
                Some(pointer) => {
                    publish::invoke_pointer(
                        world,
                        state,
                        stream,
                        canvas,
                        window,
                        modifiers,
                        target,
                        pointer,
                        select_host,
                        pre_activated,
                    );
                }
                None => publish::activate(
                    world,
                    state,
                    stream,
                    canvas,
                    window,
                    modifiers,
                    target,
                    select_host,
                    pre_activated,
                ),
            }
        }
        DefaultAction::ImplicitSubmit { field } => {
            if let Some(field) = resolve(world, state, field) {
                field_input::submit_implicitly(world, state, field, stream, canvas, window, modifiers);
            }
        }
        DefaultAction::SubmitPopup { popup } => {
            if let Some(popup) = resolve(world, state, popup) {
                popup::close_submitted(world, state, stream, canvas, popup, modifiers);
            }
        }
        DefaultAction::ResetForm { form } => {
            if let Some(form) = resolve(world, state, form) {
                controls::form::reset(world, state, form);
            }
        }
        DefaultAction::RunCommand {
            invoker,
            target,
            command,
        } => {
            if let (Some(invoker), Some(target)) = (resolve(world, state, invoker), resolve(world, state, target)) {
                popup::run_command(world, state, stream, canvas, modifiers, invoker, target, &command);
            }
        }
    }
}
