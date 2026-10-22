use acacia_input::{
    plugin::{DeviceConnectedEvent, DeviceDisconnectedEvent},
    ActionId, ActionPhase, ActionValue, FrameInput, InputResource,
};

pub(in crate::scenario) const ROUTING_CONFIG: &str = r#"

log_capacity = 32

[maps.Gameplay.actions.Jump]
type = "Button"

[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"

[maps.Gameplay.actions.Unrelated]
type = "Button"

[[maps.Gameplay.actions.Unrelated.bindings]]
path = "Keyboard/Enter"
"#;

pub(in crate::scenario) const CUSTOM_CONFIG: &str = r#"

[valueTypes.HandJoint]
fields = [
  { name = "B0", type = "Button" },
  { name = "B1", type = "Button" },
  { name = "B2", type = "Button" },
  { name = "B3", type = "Button" },
]

[maps.Debug.actions.Hand]
type = "PassThrough"
value = "HandJoint"

[[maps.Debug.actions.Hand.bindings]]
path = "XRController/Left/Joint"
"#;

pub(in crate::scenario) const JUMP_PHASE_SEQUENCE: &str =
    "frame1=Waiting, frame2=Performed, frame3=Performed, frame4=Canceled, frame5=Waiting";
pub(in crate::scenario) const JUMP_EVENT_SEQUENCE: &str =
    "frames=[2,2,4] with exact reviewed Started, Performed, and Canceled values";
pub(in crate::scenario) const UNRELATED_PHASE_SEQUENCE: &str = "Waiting on frames 1,2,3,4,5";
pub(in crate::scenario) const MALFORMED_PROJECTION_UNCHANGED: &str =
    "devices, raw controls, actions, and pending events equal the recorded pre-submit projection, and the frame advanced by one";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum ReviewedPhase {
    Waiting,
    Started,
    Performed,
    Canceled,
}

impl From<ActionPhase> for ReviewedPhase {
    fn from(value: ActionPhase) -> Self {
        match value {
            ActionPhase::Waiting => Self::Waiting,
            ActionPhase::Started => Self::Started,
            ActionPhase::Performed => Self::Performed,
            ActionPhase::Canceled => Self::Canceled,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedAction {
    Jump,
    Unrelated,
    Other(u64),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ActionProjection {
    phase: ReviewedPhase,
    actuated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ActionEventProjection {
    action: ReviewedAction,
    phase: ReviewedPhase,
    actuated: bool,
    frame: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct RoutingFrameProjection {
    frame: u64,
    jump: ActionProjection,
    unrelated: ActionProjection,
    events: Vec<ActionEventProjection>,
}

pub(in crate::scenario) fn action_id(
    input: &InputResource,
    path: &str,
) -> Result<ActionId, String> {
    input
        .action_maps
        .action_id(path)
        .ok_or_else(|| format!("reviewed input action `{path}` does not exist"))
}

pub(in crate::scenario) fn drive_and_project(
    input: &mut InputResource,
    held: &[&str],
    jump: ActionId,
    unrelated: ActionId,
    delta: f64,
) -> Result<RoutingFrameProjection, String> {
    input.drive_keyboard_held(held);
    input.resolve_current_raw_state(delta);
    let snapshot = input
        .primary()
        .last_snapshot()
        .ok_or_else(|| "resolved reviewed input frame did not publish a snapshot".to_owned())?;
    let events = input
        .primary()
        .pending_action_events
        .iter()
        .map(|event| ActionEventProjection {
            action: if event.action_id == jump {
                ReviewedAction::Jump
            } else if event.action_id == unrelated {
                ReviewedAction::Unrelated
            } else {
                ReviewedAction::Other(event.action_id.0)
            },
            phase: event.phase.into(),
            actuated: event.value.as_bool(),
            frame: event.frame,
        })
        .collect();
    Ok(RoutingFrameProjection {
        frame: snapshot.frame,
        jump: action_projection(input, jump),
        unrelated: action_projection(input, unrelated),
        events,
    })
}

pub(in crate::scenario) fn reviewed_routing_projection() -> Vec<RoutingFrameProjection> {
    vec![
        routing_frame(1, ReviewedPhase::Waiting, false, &[]),
        routing_frame(
            2,
            ReviewedPhase::Performed,
            true,
            &[
                (ReviewedPhase::Started, true),
                (ReviewedPhase::Performed, true),
            ],
        ),
        routing_frame(3, ReviewedPhase::Performed, true, &[]),
        routing_frame(
            4,
            ReviewedPhase::Canceled,
            false,
            &[(ReviewedPhase::Canceled, false)],
        ),
        routing_frame(5, ReviewedPhase::Waiting, false, &[]),
    ]
}

pub(in crate::scenario) fn jump_phase_observation(actual: &[RoutingFrameProjection]) -> String {
    let expected = reviewed_routing_projection();
    let actual_projection = actual
        .iter()
        .map(|frame| (frame.frame, frame.jump.phase))
        .collect::<Vec<_>>();
    let expected_projection = expected
        .iter()
        .map(|frame| (frame.frame, frame.jump.phase))
        .collect::<Vec<_>>();
    if actual_projection == expected_projection {
        JUMP_PHASE_SEQUENCE.to_owned()
    } else {
        format!("observed Jump frame/phase projection {actual_projection:?}")
    }
}

pub(in crate::scenario) fn jump_event_observation(actual: &[RoutingFrameProjection]) -> String {
    let actual_projection = actual
        .iter()
        .flat_map(|frame| frame.events.iter().cloned())
        .collect::<Vec<_>>();
    let expected_projection = reviewed_routing_projection()
        .into_iter()
        .flat_map(|frame| frame.events)
        .collect::<Vec<_>>();
    if actual_projection == expected_projection {
        JUMP_EVENT_SEQUENCE.to_owned()
    } else {
        format!("observed routed event projection {actual_projection:?}")
    }
}

pub(in crate::scenario) fn unrelated_phase_observation(
    actual: &[RoutingFrameProjection],
) -> String {
    let expected = reviewed_routing_projection();
    let actual_projection = actual
        .iter()
        .map(|frame| (frame.frame, frame.unrelated.clone()))
        .collect::<Vec<_>>();
    let expected_projection = expected
        .iter()
        .map(|frame| (frame.frame, frame.unrelated.clone()))
        .collect::<Vec<_>>();
    if actual_projection == expected_projection {
        UNRELATED_PHASE_SEQUENCE.to_owned()
    } else {
        format!("observed Unrelated frame projection {actual_projection:?}")
    }
}

pub(in crate::scenario) fn unrelated_event_count(actual: &[RoutingFrameProjection]) -> u64 {
    let count = actual
        .iter()
        .flat_map(|frame| &frame.events)
        .filter(|event| event.action == ReviewedAction::Unrelated)
        .count();
    u64::try_from(count).expect("reviewed input event count fits u64")
}

fn action_projection(input: &InputResource, action: ActionId) -> ActionProjection {
    let actuated = input.primary().intent_log.is_pressed(action);
    let phase = input
        .primary()
        .pending_action_events
        .iter()
        .rev()
        .find(|event| event.action_id == action)
        .map(|event| event.phase.into())
        .unwrap_or(if actuated {
            ReviewedPhase::Performed
        } else {
            ReviewedPhase::Waiting
        });
    ActionProjection { phase, actuated }
}

fn routing_frame(
    frame: u64,
    jump_phase: ReviewedPhase,
    jump_actuated: bool,
    events: &[(ReviewedPhase, bool)],
) -> RoutingFrameProjection {
    RoutingFrameProjection {
        frame,
        jump: ActionProjection {
            phase: jump_phase,
            actuated: jump_actuated,
        },
        unrelated: ActionProjection {
            phase: ReviewedPhase::Waiting,
            actuated: false,
        },
        events: events
            .iter()
            .map(|&(phase, actuated)| ActionEventProjection {
                action: ReviewedAction::Jump,
                phase,
                actuated,
                frame,
            })
            .collect(),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct PendingActionProjection {
    action_id: u64,
    phase: ReviewedPhase,
    value: ActionValue,
    timestamp_bits: u64,
    frame: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PendingSchemeProjection {
    old_scheme: Option<String>,
    new_scheme: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PendingDeviceProjection {
    device_id: u32,
    device_type: String,
    device_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::scenario) struct InputProjection {
    frame: u64,
    time_bits: u64,
    known_device_ids: Vec<u32>,
    gamepad_devices: Vec<(u32, String, bool)>,
    generic_controls: Vec<(u32, ActionValue)>,
    action_value: ActionValue,
    previous_action_value: Option<ActionValue>,
    pending_action_events: Vec<PendingActionProjection>,
    pending_scheme_changes: Vec<PendingSchemeProjection>,
    pending_device_connected: Vec<PendingDeviceProjection>,
    pending_device_disconnected: Vec<PendingDeviceProjection>,
    injected_frame: Option<FrameInput>,
    snapshot_history: Vec<FrameInput>,
}

impl InputProjection {
    pub(in crate::scenario) fn capture(input: &InputResource, action: ActionId) -> Self {
        let mut known_device_ids = input
            .known_devices
            .keys()
            .map(|device| device.0)
            .collect::<Vec<_>>();
        known_device_ids.sort_unstable();
        let mut gamepad_devices = input
            .raw_state
            .gamepads
            .iter()
            .map(|gamepad| (gamepad.device_id.0, gamepad.name.clone(), gamepad.connected))
            .collect::<Vec<_>>();
        gamepad_devices.sort_by_key(|left| left.0);
        let mut generic_controls = input
            .raw_state
            .generic_controls
            .iter()
            .map(|(control, value)| (control.0, value.clone()))
            .collect::<Vec<_>>();
        generic_controls.sort_by_key(|left| left.0);
        Self {
            frame: input.frame,
            time_bits: input.time.to_bits(),
            known_device_ids,
            gamepad_devices,
            generic_controls,
            action_value: input.primary().intent_log.current_value(action),
            previous_action_value: input.primary().prev_values.get(&action).cloned(),
            pending_action_events: input
                .primary()
                .pending_action_events
                .iter()
                .map(|event| PendingActionProjection {
                    action_id: event.action_id.0,
                    phase: event.phase.into(),
                    value: event.value.clone(),
                    timestamp_bits: event.timestamp.to_bits(),
                    frame: event.frame,
                })
                .collect(),
            pending_scheme_changes: input
                .primary()
                .pending_scheme_changes
                .iter()
                .map(|event| PendingSchemeProjection {
                    old_scheme: event.old_scheme.clone(),
                    new_scheme: event.new_scheme.clone(),
                })
                .collect(),
            pending_device_connected: project_device_events(&input.pending_device_connected),
            pending_device_disconnected: project_device_events(&input.pending_device_disconnected),
            injected_frame: input.primary().injected_frame.clone(),
            snapshot_history: input.primary().snapshot_history.iter().cloned().collect(),
        }
    }

    /// The projection without the frame clock and the snapshot history, which
    /// advance on every poll whatever its events were.
    pub(in crate::scenario) fn without_clock(&self) -> Self {
        Self {
            frame: 0,
            time_bits: 0,
            snapshot_history: Vec::new(),
            ..self.clone()
        }
    }

    #[cfg(test)]
    pub(in crate::scenario) fn frame(&self) -> u64 {
        self.frame
    }

    #[cfg(test)]
    pub(in crate::scenario) fn action_actuated(&self) -> bool {
        self.action_value.as_bool()
    }

    #[cfg(test)]
    pub(in crate::scenario) fn pending_action_event_count(&self) -> usize {
        self.pending_action_events.len()
    }

    #[cfg(test)]
    pub(in crate::scenario) fn known_device_count(&self) -> usize {
        self.known_device_ids.len()
    }
}

fn project_device_events<T>(events: &[T]) -> Vec<PendingDeviceProjection>
where
    T: ProjectDeviceEvent,
{
    events
        .iter()
        .map(|event| PendingDeviceProjection {
            device_id: event.device_id(),
            device_type: event.device_type().to_owned(),
            device_name: event.device_name().to_owned(),
        })
        .collect()
}

trait ProjectDeviceEvent {
    fn device_id(&self) -> u32;
    fn device_type(&self) -> &str;
    fn device_name(&self) -> &str;
}

impl ProjectDeviceEvent for DeviceConnectedEvent {
    fn device_id(&self) -> u32 {
        self.device_id.0
    }

    fn device_type(&self) -> &str {
        &self.device_type
    }

    fn device_name(&self) -> &str {
        &self.device_name
    }
}

impl ProjectDeviceEvent for DeviceDisconnectedEvent {
    fn device_id(&self) -> u32 {
        self.device_id.0
    }

    fn device_type(&self) -> &str {
        &self.device_type
    }

    fn device_name(&self) -> &str {
        &self.device_name
    }
}

pub(in crate::scenario) fn malformed_projection_observation(
    before: &InputProjection,
    after: &InputProjection,
) -> String {
    if after.frame == before.frame + 1 && before.without_clock() == after.without_clock() {
        MALFORMED_PROJECTION_UNCHANGED.to_owned()
    } else {
        format!("input projection changed from {before:?} to {after:?}")
    }
}
