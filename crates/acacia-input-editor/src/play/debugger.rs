#[cfg(feature = "input-maps")]
use acacia_editor_play::{PlayInputAction, PlayInputContext, PlayInputScheme, PlayInputUser};
use acacia_editor_play::{PlayInputDevice, PlayInputState};
use acacia_input::{InputProvider, engine::InputState};

pub(super) fn state(input: &InputState) -> PlayInputState {
    let mut result = PlayInputState {
        devices: input
            .providers
            .devices()
            .iter()
            .map(|device| PlayInputDevice {
                id: device.id.0,
                kind: device.layout.to_string(),
                name: device.name.clone(),
            })
            .collect(),
        ..Default::default()
    };
    result.devices.sort_by_key(|device| device.id);
    result
}

#[cfg(feature = "input-maps")]
pub(super) fn with_actions(
    mut result: PlayInputState,
    input: &InputState,
    handlers: &[acacia_runtime::InputHandlerInfo],
) -> PlayInputState {
    result.schemes = input
        .action_maps
        .schemes
        .iter()
        .map(|scheme| PlayInputScheme {
            name: scheme.name.clone(),
            requires: acacia_input::engine::control_scheme_requires(scheme).to_vec(),
            default: acacia_input::engine::control_scheme_default(scheme),
        })
        .collect();
    for user in input.users() {
        let state = input.user(user).expect("the registry yields live users");
        let index = user.index().expect("the registry yields valid handles");
        result.users.push(PlayInputUser {
            index,
            scheme: state.active_scheme.clone(),
            devices: state.paired_devices().map(|device| device.0).collect(),
            contexts: state
                .context_stack
                .iter()
                .map(|context| {
                    let descriptor = acacia_input::engine::input_context_descriptor(context);
                    PlayInputContext {
                        name: descriptor.name.clone(),
                        map: descriptor.map.clone(),
                        priority: descriptor.priority,
                        blocking: format!("{:?}", descriptor.blocking),
                        blocked: state
                            .context_stack
                            .is_blocked(acacia_input::engine::input_context_id(context)),
                    }
                })
                .collect(),
        });
        for intent in state.intent_log.read_trace(0) {
            let named = input.action_maps.maps.values().find_map(|map| {
                map.actions
                    .values()
                    .find(|action| action.action_id == intent.action_id)
                    .map(|action| (map.name.clone(), action.name.clone()))
            });
            let (map, action) = named.unwrap_or_else(|| (String::new(), intent.action_id.0.to_string()));
            result.trace.push(acacia_editor_play::PlayInputTraceEntry {
                user: index,
                sequence: intent.sequence,
                map,
                action,
                phase: format!("{:?}", intent.phase),
                value: format!("{:?}", intent.value),
                device: intent.device_id.map(|device| device.0),
                timestamp: intent.timestamp,
                frame: intent.frame,
            });
        }
        for map in input.action_maps.maps.values() {
            for action in map.actions.values() {
                result.actions.push(PlayInputAction {
                    user: index,
                    map: map.name.clone(),
                    action: action.name.clone(),
                    phase: format!("{:?}", state.intent_log.current_phase(action.action_id)),
                    value: format!("{:?}", state.intent_log.current_value(action.action_id)),
                    handlers: handlers
                        .iter()
                        .filter(|handler| handler.user_index == index && handler.action_id == action.action_id.0)
                        .map(|handler| acacia_editor_play::PlayInputHandler {
                            event: handler.event.clone(),
                            owner: handler.owner.clone(),
                            execution_order: handler.execution_order,
                            method: handler.method.clone(),
                            enabled: handler.enabled,
                        })
                        .collect(),
                });
            }
        }
    }
    result.actions.sort_by_key(PlayInputAction::key);
    result.trace.sort_by(|left, right| {
        left.timestamp
            .total_cmp(&right.timestamp)
            .then_with(|| left.user.cmp(&right.user))
            .then_with(|| left.sequence.cmp(&right.sequence))
    });
    result
}
