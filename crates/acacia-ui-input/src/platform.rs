//! What a platform accessibility client asks of a document, carried out.
//!
//! A screen reader moves focus, invokes a control, sets a number and replaces
//! text. Those are the changes a pointer and a keyboard already make, so they
//! run through the same reducers and publish the same actions: there is no way
//! in here to change a document that an ordinary interaction cannot.
//!
//! A client may only act on what it was told. A request names a node by the
//! identity the last published tree gave it, so a request that arrives after
//! the element it named is gone does nothing rather than landing on whatever
//! took its place.

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiElementId};
use acacia_window::{
    WindowAccessibility, WindowAccessibilityAction, WindowAccessibilityNodeId, WindowAccessibilityRequest,
};

use super::publish::{invoke, push_number_changed};
use super::reduce;
use super::*;

/// Carry out everything the platform asked since the last frame.
///
/// It runs with the input pass, before the pointer and the keyboard: what a
/// client asked for happened while the previous frame was on screen.
pub fn ui_accessibility_action_system(world: &mut World) {
    let asked = {
        let Some(mut accessibility) = world.resources().borrow_mut::<WindowAccessibility>() else {
            return;
        };
        if !accessibility.has_actions() {
            return;
        }
        accessibility.take_actions()
    };

    let frame_context = ui_frame_context(world);
    let resources = world.resources();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue
        .as_deref_mut()
        .map(acacia_ui_mount::action_events::UiActionSink::new);
    let screens = resources.borrow::<acacia_ui_mount::screen_flow::UiScreenStack>();
    let mut window_menus = resources.borrow_mut::<acacia_window::WindowMenus>();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for action in asked {
        let Some((entity, node)) = addressed(&store, &action) else {
            continue;
        };
        let covered = focus::settle::covered_with_screens(&store, screens.as_deref(), entity);
        let Some(state) = store.get_mut(entity) else {
            continue;
        };
        let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
        let mut select_host = window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
            menus,
            context: &frame_context,
            runtime_viewport,
        });
        apply(
            state,
            stream.as_mut(),
            entity,
            node,
            action.request,
            covered,
            select_host.as_mut(),
        );
    }
}

/// The canvas and node one request names, or nothing when it names an element
/// that is no longer published.
fn addressed(store: &UiDocumentStore, action: &WindowAccessibilityAction) -> Option<(Entity, u32)> {
    store.iter().find_map(|(&entity, state)| {
        if state.target_window != action.window {
            return None;
        }
        let id = element_id(action.target, state);
        let node = state.resolve(id).ok()?;
        state.semantics().get(id).map(|_| (entity, node))
    })
}

/// The handle a platform node id stands for on `state`.
///
/// One mount owns a contiguous slot range, so a slot alone says which canvas a
/// node belongs to; asking the canvas about a slot outside its range refuses it
/// as foreign, which is how the search skips to the next canvas.
fn element_id(target: WindowAccessibilityNodeId, state: &MountedUiInstance) -> UiElementId {
    UiElementId::new(target.0, state.generation())
}

/// Carry out one request on `state`, which takes no focus while a modal scope
/// up on one of its hosts has it `covered`.
fn apply(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    entity: Entity,
    node: u32,
    request: WindowAccessibilityRequest,
    covered: bool,
    select_host: Option<&mut select::SelectMenuHost<'_>>,
) {
    if is_within_disabled_control(state.view(), node) {
        return;
    }
    let window = state.target_window;
    let modifiers = UiActionModifiers::EMPTY;
    match request {
        WindowAccessibilityRequest::Focus => {
            let target = focus_target(state.view(), node);
            // A modal scope keeps focus wherever the ask came from.
            if covered || !focus::may_take(state.view(), target) {
                return;
            }
            if let Some(previous) = seat_focus(state, target, focus::UiFocusModality::Programmatic) {
                push_focus_change(
                    stream,
                    entity,
                    window,
                    modifiers,
                    previous.map(|node| UiActionSource::new(state, node)),
                    target.map(|node| UiActionSource::new(state, node)),
                );
            }
        }
        WindowAccessibilityRequest::Invoke => {
            if covered && control_kind(state.view(), node) == Some(ControlKind::TextInput) {
                return;
            }
            invoke(state, stream, entity, window, modifiers, node, select_host);
        }
        WindowAccessibilityRequest::SetValue(value) => {
            let Some(control) = nearest_interactive_control(state.view(), node) else {
                return;
            };
            let field = controls::field_variant::is_numeric(state.view(), control);
            if (!matches!(
                control_kind(state.view(), control),
                Some(ControlKind::Slider | ControlKind::SplitView)
            ) && !field)
                || (field && controls::text_field_policy(state, control).read_only)
            {
                return;
            }
            let value = value.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
            if let Some(value) = controls::set_control_value(state, control, value) {
                push_number_changed(
                    stream,
                    entity,
                    UiActionSource::new(state, control),
                    window,
                    modifiers,
                    value,
                );
            }
        }
        WindowAccessibilityRequest::SetText(text) => {
            let Some(control) = nearest_interactive_control(state.view(), node) else {
                return;
            };
            if control_kind(state.view(), control) != Some(ControlKind::TextInput) {
                return;
            }
            let Some(written) = reduce::replace_text(state, control, &text) else {
                return;
            };
            let Some(stream) = stream else {
                return;
            };
            push_text_changed(
                stream,
                entity,
                UiActionSource::new(state, control),
                window,
                modifiers,
                &written,
            );
        }
    }
}
