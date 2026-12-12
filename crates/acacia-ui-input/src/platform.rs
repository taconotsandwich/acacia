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
use acacia_ui_text::TextAffinity;
use acacia_window::{WindowAccessibility, WindowAccessibilityAction, WindowAccessibilityRequest};

use super::publish::{activate_without_pointer, clicks_when_activated, push_number_changed, push_number_input};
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

    apply_requests(world, asked);
    super::ui_event_dispatch_system(world);
}

fn apply_requests(world: &World, asked: Vec<WindowAccessibilityAction>) {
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
        let Some((entity, element_id, node)) = addressed(&store, &action) else {
            continue;
        };
        let resolved_selection = match &action.request {
            WindowAccessibilityRequest::SetTextSelection(selection) => {
                let Some(anchor) = acacia_ui_mount::systems::accessibility::resolve_accessibility_text_position(
                    &store,
                    element_id,
                    selection.anchor,
                ) else {
                    continue;
                };
                let Some(focus) = acacia_ui_mount::systems::accessibility::resolve_accessibility_text_position(
                    &store,
                    element_id,
                    selection.focus,
                ) else {
                    continue;
                };
                Some((anchor, focus))
            }
            _ => None,
        };
        if focus::settle::covered_with_screens(&store, screens.as_deref(), entity) {
            continue;
        }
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
            resolved_selection,
            select_host.as_mut(),
        );
    }
}

/// The canvas, element handle and node one request names, or nothing when it
/// names an element that is no longer published or whose generation has retired.
fn addressed(store: &UiDocumentStore, action: &WindowAccessibilityAction) -> Option<(Entity, UiElementId, u32)> {
    let (entity, id) = acacia_ui_mount::systems::accessibility::resolve_accessibility_node(store, action.target)?;
    let state = store.get(entity)?;
    if state.target_window != action.window {
        return None;
    }
    let node = state.resolve(id).ok()?;
    state.semantics().get(id).map(|_| (entity, id, node))
}

/// Carry out one request on an element exposed to assistive technology.
fn apply(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    entity: Entity,
    node: u32,
    request: WindowAccessibilityRequest,
    resolved_selection: Option<((usize, TextAffinity), (usize, TextAffinity))>,
    select_host: Option<&mut select::SelectMenuHost<'_>>,
) {
    let view = state.view();
    if is_within_disabled_control(view, node)
        || acacia_ui_mount::systems::inert::is_inert(view, node)
        || focus::active_trap(view).is_some_and(|trap| view.is_open_popup(trap) && !focus::contains(view, trap, node))
    {
        return;
    }
    let window = state.target_window;
    let modifiers = UiActionModifiers::EMPTY;
    match request {
        WindowAccessibilityRequest::Focus => {
            let target = focus_target(state.view(), node);
            // A modal scope keeps focus wherever the ask came from.
            if !focus::may_take(state.view(), target) {
                return;
            }
            if let Some(previous) = seat_focus(state, target, focus::UiFocusModality::Programmatic) {
                let mut stream = stream;
                focus::flush_field_commit(state, stream.as_deref_mut(), entity, window, modifiers);
                push_focus_change(
                    state,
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
            // An invoke is a click, as a browser makes one for assistive
            // technology: a listener of that click can cancel what it does.
            let click = clicks_when_activated(state.view(), node);
            activate_without_pointer(state, stream, entity, window, modifiers, node, click, select_host);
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
                let mut stream = stream;
                let source = UiActionSource::new(state, control);
                push_number_input(
                    state,
                    stream.as_deref_mut(),
                    entity,
                    source.clone(),
                    window,
                    modifiers,
                    value,
                );
                push_number_changed(state, stream, entity, source, window, modifiers, value);
                field_edit::sync_committed_baseline(state, control);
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
            field_edit::sync_committed_baseline(state, control);
            let Some(stream) = stream else {
                return;
            };
            let source = UiActionSource::new(state, control);
            push_text_input(state, stream, entity, source.clone(), window, modifiers, &written);
            push_text_changed(state, stream, entity, source, window, modifiers, &written);
        }
        WindowAccessibilityRequest::SetTextSelection(_) => {
            let Some(control) = nearest_interactive_control(state.view(), node) else {
                return;
            };
            if control_kind(state.view(), control) != Some(ControlKind::TextInput) {
                return;
            }
            let Some((mut anchor, mut focus)) = resolved_selection else {
                return;
            };
            if controls::field_variant::is_password(state.view(), control) {
                let raw = state.direct_text_content(control).unwrap_or_default();
                anchor.0 = acacia_ui_text::unmasked_offset(&raw, anchor.0);
                focus.0 = acacia_ui_text::unmasked_offset(&raw, focus.0);
            }
            reduce::set_text_selection(state, control, anchor, focus);
            acacia_ui_mount::systems::selection_actions::flush(state, stream, entity, modifiers);
        }
        WindowAccessibilityRequest::ReplaceSelectedText(text) => {
            let Some(control) = nearest_interactive_control(state.view(), node) else {
                return;
            };
            if control_kind(state.view(), control) != Some(ControlKind::TextInput) {
                return;
            }
            let number_before = controls::field_variant::is_numeric(state.view(), control)
                .then(|| controls::control_value(state.view(), control));
            let Some(written) = reduce::replace_selected_text(state, control, &text) else {
                return;
            };
            if let Some(stream) = stream.as_deref_mut() {
                push_text_input(
                    state,
                    stream,
                    entity,
                    UiActionSource::new(state, control),
                    window,
                    modifiers,
                    &written,
                );
            }
            if let Some(before) = number_before {
                let after = controls::control_value(state.view(), control);
                if before != after {
                    push_number_input(
                        state,
                        stream,
                        entity,
                        UiActionSource::new(state, control),
                        window,
                        modifiers,
                        after,
                    );
                }
            }
        }
    }
}
