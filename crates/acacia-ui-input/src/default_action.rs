//! What a cancelable event goes on to do, held for its listeners and run
//! once they let it.
//!
//! DOM dispatch runs an event's listeners and then its default action, unless
//! a listener canceled the event (DOM §2.9, §2.10). A listener here is a
//! script, and scripts run in `Update`, after input has published the event.
//! So when an element on the event's path names it in `acacia-on` or
//! `acacia-on-capture` -- the one way to register a listener that can cancel
//! it -- the default waits on the canvas, and `ui_default_action_system`
//! runs it in `LateUpdate`, after the commands the scripts wrote, unless one
//! of them canceled it. An event nothing listens to runs its default where
//! it was published.
//!
//! A default that publishes a further cancelable event (a click's activation
//! submitting a form, a key's or assistive technology's firing a click)
//! holds that event's default in turn when something listens to it: its
//! scripts see it on the next frame, so each such hop costs one frame and
//! every other hop none.

use std::ops::Range;

use acacia_ui_api::UiElementId;
use acacia_ui_mount::action_events::{UiActionQueueExt, has_listener};
use acacia_ui_mount::mounted::interaction::{DefaultAction, HeldDefault, PointerActivation, PreActivation};

use super::*;

/// The records of the `keydown`s and `keyup`s one input step published that
/// a listener may cancel.
#[derive(Default)]
pub(super) struct KeysHeard {
    /// Every one of them: what the step's keys activate or submit waits on
    /// any of them.
    pub(super) all: Vec<Range<u64>>,
    /// The `keydown`s alone, whose default is also the text the step's key
    /// types and the edits it makes.
    pub(super) down: Vec<Range<u64>>,
}

/// The stream's next sequence: the one the next record pushed takes.
pub(super) fn cursor(stream: Option<&UiActionSink<'_>>) -> u64 {
    stream.map_or(0, |stream| stream.queue().ui_next_cursor())
}

/// The records an event pushed at `node` since `from`, when a listener on
/// its path can cancel it; `None` when nothing listens or nothing was pushed.
pub(super) fn listened(
    state: &MountedUiInstance,
    stream: Option<&UiActionSink<'_>>,
    node: u32,
    key: UiEventKey,
    from: u64,
) -> Option<Range<u64>> {
    let records = from..cursor(stream);
    (!records.is_empty() && key.id.cancelable(key.phase) && has_listener(state, node, key)).then_some(records)
}

/// Hold `action` until the listeners of the events that published `events`
/// have had their frame.
pub(super) fn hold(
    state: &mut MountedUiInstance,
    events: Vec<Range<u64>>,
    modifiers: UiActionModifiers,
    action: DefaultAction,
) {
    let index = state.held_defaults.len();
    hold_at(state, index, events, modifiers, action);
}

/// [`hold`], ahead of the defaults held from `index` on: a default runs
/// after every default held before it, so one that must run first is held
/// where it belongs.
pub(super) fn hold_at(
    state: &mut MountedUiInstance,
    index: usize,
    events: Vec<Range<u64>>,
    modifiers: UiActionModifiers,
    action: DefaultAction,
) {
    let held = HeldDefault {
        events,
        canceled: false,
        modifiers,
        action,
    };
    state.held_defaults.insert(index, held);
}

/// Hold the activation behaviour of a click at `target`, after changing the
/// checkedness of the checkbox or radio it activates as the click is
/// dispatched (HTML §4.10.5.5, legacy-pre-activation behaviour).
pub(super) fn hold_activation(
    state: &mut MountedUiInstance,
    events: Vec<Range<u64>>,
    modifiers: UiActionModifiers,
    target: u32,
    pointer: Option<PointerActivation>,
) {
    let reaches = pointer.is_none_or(|pointer| publish::pointer_reaches_activation(state, target, pointer));
    let pre_activation = if reaches { pre_activate(state, target) } else { None };
    let target = state.identify(target);
    hold(
        state,
        events,
        modifiers,
        DefaultAction::Activate {
            target,
            pointer,
            pre_activation,
        },
    );
}

/// Check or flip the checkbox or radio a click at `target` activates,
/// remembering what it was. Anything else a click activates changes nothing
/// before its default runs.
fn pre_activate(state: &mut MountedUiInstance, target: u32) -> Option<PreActivation> {
    let view = state.view();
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
        Some(ControlKind::Toggle) => {
            let was_checked = state.is_checked(control);
            controls::toggle_checked(state, control);
            Some(PreActivation::Toggle {
                control: state.identify(control),
                was_checked,
            })
        }
        Some(ControlKind::Radio) => {
            let previous = controls::radio::members(view, control)
                .into_iter()
                .find(|&member| view.is_checked(member));
            controls::select_radio(state, control)?;
            Some(PreActivation::Radio {
                control: state.identify(control),
                previous: previous.map(|node| state.identify(node)),
            })
        }
        _ => None,
    }
}

/// Put back the checkedness a canceled click changed (HTML §4.10.5.5,
/// legacy-canceled-activation behaviour).
fn restore(state: &mut MountedUiInstance, pre_activation: PreActivation) {
    match pre_activation {
        PreActivation::Toggle { control, was_checked } => {
            if let Ok(control) = state.resolve(control) {
                controls::set_checked(state, control, was_checked);
            }
        }
        PreActivation::Radio { control, previous } => match previous.and_then(|node| state.resolve(node).ok()) {
            Some(previous) => {
                controls::set_checked(state, previous, true);
            }
            None => {
                if let Ok(control) = state.resolve(control) {
                    controls::set_checked(state, control, false);
                }
            }
        },
    }
}

/// Run every default the frame's listeners did not cancel, and put back what
/// a canceled click changed.
///
/// It runs in `LateUpdate`, after the commands scripts wrote in `Update` are
/// applied, so a cancel written there reaches the default it names. The
/// defaults held when it starts are the ones whose events scripts have heard;
/// one it holds while running waits for the next frame's scripts, which it
/// asks for.
pub fn ui_default_action_system(world: &mut World) {
    let held_any = world
        .get_resource::<UiDocumentStore>()
        .is_some_and(|store| store.iter().any(|(_, state)| !state.held_defaults.is_empty()));
    if !held_any {
        return;
    }
    let frame_context = ui_frame_context(world);
    let still_held = {
        let resources = world.resources();
        let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
            return;
        };
        let mut queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = queue.as_deref_mut().map(UiActionSink::new);
        let mut window_menus = resources.borrow_mut::<acacia_window::WindowMenus>();
        let mut still_held = false;
        for (&canvas, state) in store.iter_mut() {
            let due = std::mem::take(&mut state.held_defaults);
            if due.is_empty() {
                continue;
            }
            let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
            let mut select_host = window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                menus,
                context: &frame_context,
                runtime_viewport,
            });
            for held in due {
                run(state, stream.as_mut(), canvas, held, select_host.as_mut());
            }
            still_held |= !state.held_defaults.is_empty();
        }
        still_held
    };
    acacia_ui_mount::systems::selection_actions::flush_world(world);
    if still_held && let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
        demand.request_frame();
    }
}

/// Run one held default, or undo what its click changed when it was
/// canceled. A default whose element is gone does nothing.
fn run(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    held: HeldDefault,
    select_host: Option<&mut select::SelectMenuHost<'_>>,
) {
    let HeldDefault {
        canceled,
        modifiers,
        action,
        ..
    } = held;
    let window = state.target_window;
    let resolve = |state: &MountedUiInstance, element: UiElementId| state.resolve(element).ok();
    match action {
        DefaultAction::Activate {
            pre_activation: Some(pre_activation),
            ..
        } if canceled => restore(state, pre_activation),
        _ if canceled => {}
        DefaultAction::Activate {
            target,
            pointer,
            pre_activation,
        } => {
            let Some(target) = resolve(state, target) else {
                return;
            };
            let pre_activated = pre_activation.is_some();
            match pointer {
                Some(pointer) => {
                    publish::invoke_pointer(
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
        DefaultAction::KeyActivate { target, click } => {
            let Some(target) = resolve(state, target) else {
                return;
            };
            publish::activate_without_pointer(state, stream, canvas, window, modifiers, target, click, select_host);
        }
        DefaultAction::TypeText { text, edits } => {
            field_input::type_into_focus(state, stream, canvas, window, modifiers, &text, edits);
        }
        DefaultAction::ImplicitSubmit { field } => {
            if let Some(field) = resolve(state, field) {
                field_input::submit_implicitly(state, field, stream, canvas, window, modifiers);
            }
        }
        DefaultAction::SubmitPopup { popup } => {
            if let Some(popup) = resolve(state, popup) {
                popup::close_submitted(state, stream, canvas, popup, modifiers);
            }
        }
        DefaultAction::ResetForm { form } => {
            if let Some(form) = resolve(state, form) {
                controls::form::reset(state, form);
            }
        }
        DefaultAction::RunCommand {
            invoker,
            target,
            command,
        } => {
            if let (Some(invoker), Some(target)) = (resolve(state, invoker), resolve(state, target)) {
                popup::run_command(state, stream, canvas, modifiers, invoker, target, &command);
            }
        }
    }
}
