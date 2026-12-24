use super::*;
use crate::mapping::ReadableActions;
use crate::mapping::candidates::DeviceView;
use crate::users::UserState;

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_user_frame(
    handle: crate::InputUser,
    state: &mut UserState,
    maps: &ActionMapSet,
    layouts: &crate::layout::LayoutTable,
    devices: &[(InputDeviceId, std::borrow::Cow<'static, str>)],
    events: &[RawInputEvent],
    interner: &ControlPathInterner,
    time: f64,
    frame: u64,
) {
    state.pending_action_events.clear();
    state.intent_log.set_sample_order(0);
    state.scratch.effective_maps = state.binding_overrides.effective(maps);
    if state.injected_frame.is_some() {
        return;
    }
    if let Some(event) = presses(events, interner, state.scheme_used).next() {
        state.last_pressed_device = Some(event.device_id);
    }
    let (scheme, used) = detect_scheme(
        events,
        interner,
        maps,
        layouts,
        state.active_scheme.as_deref(),
        devices,
        state.scheme_used,
    );
    state.scheme_used = used;
    apply_detected_scheme(scheme, handle, state, frame);
    let maps = state.scratch.effective_maps.as_ref().unwrap_or(maps);
    state.scratch.active_maps = context_maps(maps, &state.context_stack, state.active_scheme.as_deref());
    state.scratch.active_maps_owned.clear();
    state
        .scratch
        .active_maps_owned
        .extend(state.scratch.active_maps.iter().map(|map| map.name.clone()));
    cancel_inactive_bindings(
        maps,
        &state.scratch.active_maps_owned,
        &mut state.intent_log,
        &mut state.accessibility,
        &mut state.prev_values,
        &mut state.interaction_states,
        &mut state.pending_action_events,
        time,
        frame,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_user_sample(
    state: &mut UserState,
    maps: &ActionMapSet,
    raw: &RawDeviceState,
    devices: &[DeviceView<'_>],
    interner: &ControlPathInterner,
    time: f64,
    frame: u64,
    delta: f64,
    transitions_only: bool,
) {
    if state.injected_frame.is_some() {
        return;
    }
    let maps = state.scratch.effective_maps.as_ref().unwrap_or(maps);
    resolve_bindings_for_maps(
        maps,
        state.active_scheme.as_deref(),
        devices,
        &state.scratch.active_maps,
        &state.provider_actions,
        &mut state.held_buttons,
        raw,
        interner,
        &mut state.intent_log,
        &mut state.accessibility,
        time,
        frame,
        &mut state.prev_values,
        &mut state.pending_action_events,
        &mut state.interaction_states,
        delta,
        transitions_only,
    );
    if !transitions_only {
        state.held_buttons.record(
            &ReadableActions {
                maps,
                active_scheme: state.active_scheme.as_deref(),
                active_maps: &state.scratch.active_maps,
                provided: &state.provider_actions,
                devices,
                raw_state: raw,
                interner,
            },
            delta,
        );
    }
}

pub(super) fn complete_user_frame(state: &mut UserState, maps: &ActionMapSet, time: f64, frame: u64) {
    let maps = state.scratch.effective_maps.as_ref().unwrap_or(maps);
    let snapshot = if let Some(mut injected) = state.injected_frame.take() {
        super::validation::normalize_frame_input(maps, &mut injected);
        inject(&injected, &mut state.intent_log);
        injected
    } else {
        maps.active_action_ids_for_map_names_into(
            &state.scratch.active_maps_owned,
            &mut state.scratch.active_action_ids,
        );
        for event in &state.pending_action_events {
            if !state.scratch.active_action_ids.contains(&event.action_id) {
                state.scratch.active_action_ids.push(event.action_id);
            }
        }
        capture(
            &state.intent_log,
            &state.scratch.active_action_ids,
            &state.pending_action_events,
            frame,
            time,
        )
    };
    let fixed_record = crate::fixed::capture_frame(state, maps, frame, &snapshot);
    if state.fixed_history.len() >= crate::users::SNAPSHOT_HISTORY_CAPACITY {
        state.fixed_history.pop_front();
    }
    state.fixed_history.push_back(fixed_record);
    state.push_snapshot(snapshot);
}
