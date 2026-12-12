use super::routing::route_window;
use super::*;

/// Routes every window's frame from [`UiInputPort`] through the canvases
/// mounted on it, publishes context & cursor ownership reports back onto
/// [`UiInputPort`], and runs UI accessibility requests.
pub fn ui_input_system(world: &mut World) {
    acacia_ui_mount::systems::selection_actions::flush_world(world);
    if world.get_resource::<UiPointerCapture>().is_none() {
        world.insert_resource(UiPointerCapture::new());
    }
    if world.get_resource::<window::UiCursorPictures>().is_none() {
        world.insert_resource(window::UiCursorPictures::default());
    }
    if world.get_resource::<window::UiReportedCursors>().is_none() {
        world.insert_resource(window::UiReportedCursors::default());
    }
    capture::release_stale(world);
    focus::settle::settle(world);
    select::poll_native_results(world);

    let mut port = world.remove_resource::<UiInputPort>().unwrap_or_default();
    if let Some(store) = world.get_resource_mut::<UiDocumentStore>() {
        for (&entity, state) in store.iter_mut() {
            if !state.forgotten_gesture_nodes.is_empty() {
                let forgotten = std::mem::take(&mut state.forgotten_gesture_nodes);
                port.queue_forget_nodes(canvas_key(entity), forgotten);
            }
        }
    }
    port.flush_forgotten_nodes();
    let frames = std::mem::take(&mut port.frames);
    let pending_text_edits = std::mem::take(&mut port.pending_text_edits);

    let frame_context = ui_frame_context(world);
    let order = acacia_ui_mount::systems::mount::routing_order(world);
    let mut answers: Vec<WindowAnswer> = Vec::new();
    {
        let time = world.get_resource::<acacia_app::Time>();
        for (window, canvases) in &order {
            let Some(frame) = frames.iter().find(|frame| frame.window == window.0) else {
                continue;
            };
            if let Some(answer) = route_window(
                world,
                &frame_context,
                *window,
                canvases,
                time.as_deref(),
                frame,
                &mut port,
            ) {
                answers.push(answer);
            }
        }
    }
    drop(frame_context);

    let took: Vec<(WindowId, acacia_core::Entity)> = answers
        .iter()
        .filter_map(|answer| Some((answer.window, answer.focus_took?)))
        .collect();
    focus::settle::settle_owners(world, &order, &took);

    let mut topology_changed = false;
    for answer in &answers {
        for key in &answer.osk_keys {
            osk::invoke_key(world, answer.window, key);
            topology_changed = true;
        }
        if answer.cancel_unconsumed
            && acacia_ui_mount::screen_flow::UiScreenStack::pop_if_cancel_allowed(world, answer.window).is_some()
        {
            topology_changed = true;
        }
    }
    osk::reconcile_closed_screens(world);
    for answer in &answers {
        if let Some((target_canvas, target_element, target_node, purpose)) = answer.osk_open {
            osk::open_for_field(
                world,
                answer.window,
                target_canvas,
                target_element,
                target_node,
                purpose,
            );
            topology_changed = true;
        }
    }
    let order = if topology_changed {
        acacia_ui_mount::systems::mount::routing_order(world)
    } else {
        order
    };
    if !pending_text_edits.is_empty() {
        apply_pending_text_edits(world, &order, &pending_text_edits);
    }

    let still_held: Vec<(WindowId, &[UiPointerId])> = answers
        .iter()
        .map(|answer| (answer.window, answer.held.as_slice()))
        .collect();
    capture::release_spent(world, &still_held);

    if answers.iter().any(|answer| answer.hover_stale)
        && let Some(demand) = world.get_resource::<acacia_app::FrameDemand>()
    {
        demand.request_frame();
    }

    let active_windows: Vec<WindowId> = order.iter().map(|(window, _)| *window).collect();
    if let Some(cursors) = world.get_resource_mut::<window::UiReportedCursors>() {
        cursors.retain_windows(&active_windows);
        for answer in &answers {
            cursors.set(answer.window, answer.owns_pointer, answer.cursor_request.clone());
        }
    }

    for answer in &answers {
        text_edit::sync_window_text_input(
            world,
            answer.window,
            answer.any_focused_input,
            answer.candidate_area,
            answer.text_input_purpose,
        );
    }

    let reports = build_window_reports(world, &order);
    port.submit_reports(reports);
    world.insert_resource(port);

    // After routing, so an activation's dialog is asked for in its own frame.
    file::serve_dialogs(world);
    request_tooltip_frame(world, world.get_resource::<acacia_app::Time>().as_deref());
    acacia_ui_mount::systems::selection_actions::flush_world(world);
}

/// Refreshes [`UiWindowReport`] context claims (focus, text input, modal state)
/// after `Update`/`LateUpdate` layout, popups, or script focus updates, while
/// preserving each window's settled hover cursor request.
pub fn publish_ui_context_claims(world: &mut World) {
    let order = acacia_ui_mount::systems::mount::routing_order(world);
    let reports = build_window_reports(world, &order);
    if let Some(port) = world.get_resource_mut::<UiInputPort>() {
        port.submit_reports(reports);
    }
}

fn build_window_reports(world: &World, order: &[(WindowId, Vec<acacia_core::Entity>)]) -> Vec<UiWindowReport> {
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return Vec::new();
    };
    let cursors = world.get_resource::<window::UiReportedCursors>();
    let screen_stack = world.get_resource::<acacia_ui_mount::screen_flow::UiScreenStack>();
    let osk_res = world.get_resource::<osk::UiOnScreenKeyboard>();
    order
        .iter()
        .map(|(window, canvases)| {
            let popups = popup::stack(&store, canvases);
            let screens = screen_stack
                .as_deref()
                .map(|stack| stack.claims_for_window(*window))
                .unwrap_or_default();
            let modal_active = popups.has_modal() || screens.iter().any(|s| s.modal);
            let answering = navigate::answering_canvas_with_screens(&store, screen_stack.as_deref(), canvases)
                .and_then(|canvas| store.get(canvas));
            let focused = answering.is_some_and(|state| {
                state
                    .focused_node
                    .is_some_and(|node| focus::is_focusable(state.view(), node))
            });
            let focused_input = store.canvases_iter_for(canvases).find_map(|state| {
                state.focused_node.and_then(|focused| {
                    (control_kind(state.view(), focused) == Some(ControlKind::TextInput) && !state.is_disabled(focused))
                        .then_some((state, focused))
                })
            });
            let text_input_claimed = focused_input.is_some();
            let text_input_purpose = focused_input
                .map(|(state, node)| text_edit::element_text_input_purpose(state.view(), node))
                .or_else(|| osk_res.as_deref().and_then(|o| o.active_purpose(*window)))
                .unwrap_or_default();
            let (claims_all_keys, claimed_keys) = focused_key_claims(answering);
            let (owns_pointer, cursor_request) = cursors.as_deref().map_or((false, None), |map| map.get(*window));
            UiWindowReport {
                window: window.0,
                focused,
                modal_active,
                text_input_claimed,
                claims_all_keys,
                claimed_keys,
                owns_pointer,
                cursor_request,
                text_input_purpose,
                screens,
            }
        })
        .collect()
}

trait StoreCanvasesExt {
    fn canvases_iter_for<'a>(
        &'a self,
        canvases: &'a [acacia_core::Entity],
    ) -> impl Iterator<Item = &'a MountedUiInstance>;
}

impl StoreCanvasesExt for UiDocumentStore {
    fn canvases_iter_for<'a>(
        &'a self,
        canvases: &'a [acacia_core::Entity],
    ) -> impl Iterator<Item = &'a MountedUiInstance> {
        canvases.iter().filter_map(|&entity| self.get(entity))
    }
}

fn apply_pending_text_edits(
    world: &World,
    order: &[(WindowId, Vec<acacia_core::Entity>)],
    edits: &[(u64, acacia_ui_api::input_port::UiInputTextEditCommand)],
) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue
        .as_deref_mut()
        .map(acacia_ui_mount::action_events::UiActionSink::new);
    let mut input_frames = resources.borrow_mut::<acacia_window::WindowInputFrames>();
    let mut window_commands = resources.borrow_mut::<acacia_window::WindowCommands>();

    for &(window_id, command) in edits {
        let Some((window, canvases)) = order.iter().find(|(window, _)| window.0 == window_id) else {
            continue;
        };
        let target = canvases.iter().copied().find_map(|canvas| {
            let state = store.get(canvas)?;
            let focused = state.focused_node?;
            (control_kind(state.view(), focused) == Some(ControlKind::TextInput) && !state.is_disabled(focused))
                .then_some((canvas, focused))
        });
        let Some((canvas, focused)) = target else {
            continue;
        };
        let Some(state) = store.get_mut(canvas) else {
            continue;
        };
        field_input::menu_edit(
            state,
            focused,
            command,
            stream.as_mut(),
            (canvas, *window),
            input_frames.as_deref_mut(),
            window_commands.as_deref_mut(),
        );
    }
}

fn focused_key_claims(answering: Option<&MountedUiInstance>) -> (bool, Vec<String>) {
    let Some(state) = answering else {
        return (false, Vec::new());
    };
    let view = state.view();
    let Some(focused) = state.focused_node.filter(|&node| focus::is_focusable(view, node)) else {
        return (false, Vec::new());
    };
    let Some(raw) = view.value(focused, "acacia-key-claims") else {
        return (false, Vec::new());
    };
    let mut all = false;
    let mut keys = Vec::new();
    for token in raw.split_ascii_whitespace() {
        if token == "*" {
            all = true;
        } else {
            keys.push(token.to_owned());
        }
    }
    (all, keys)
}

/// Ask for the frame the earliest waiting tooltip opens on.
fn request_tooltip_frame(world: &World, time: Option<&acacia_app::Time>) {
    let wait = world.get_resource::<UiDocumentStore>().and_then(|store| {
        store
            .iter()
            .filter_map(|(_, state)| {
                let scale = acacia_ui_mount::systems::active_clock_scale(time, state.clock)?;
                let now = acacia_ui_mount::systems::clock_time_secs(time, state.clock);
                popup::tooltip_wait(state, now).map(|delay| delay / f64::from(scale))
            })
            .reduce(f64::min)
    });
    let Some(wait) = wait.and_then(|wait| std::time::Duration::try_from_secs_f64(wait).ok()) else {
        return;
    };
    if let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
        demand.request_frame_after(wait);
    }
}

/// What one window's routing pass leaves for that window to be told.
pub(super) struct WindowAnswer {
    pub(super) window: WindowId,
    pub(super) held: Vec<UiPointerId>,
    pub(super) any_focused_input: bool,
    pub(super) candidate_area: Option<acacia_core::Rect>,
    pub(super) owns_pointer: bool,
    pub(super) cursor_request: Option<UiCursorRequest>,
    pub(super) focus_took: Option<acacia_core::Entity>,
    pub(super) hover_stale: bool,
    pub(super) text_input_purpose: acacia_ui_api::input_port::UiTextInputPurpose,
    pub(super) cancel_unconsumed: bool,
    pub(super) osk_keys: Vec<String>,
    pub(super) osk_open: Option<(
        acacia_core::Entity,
        acacia_ui_api::UiElementId,
        u32,
        acacia_ui_api::input_port::UiTextInputPurpose,
    )>,
}
