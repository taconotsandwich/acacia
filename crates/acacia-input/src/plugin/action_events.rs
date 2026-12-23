use std::time::Duration;

use super::InputState;
use crate::snapshot::FrameInput;
use crate::{ActionId, ActionPhase, InputDeviceId, InputUser, InputValue};
use acacia_ecs::system::param::EventWriter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputActionEvent {
    Started,
    Performed,
    Actuated,
    Canceled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActionEvent {
    pub user: InputUser,
    pub action: ActionId,
    pub event: InputActionEvent,
    pub value: InputValue,
    pub device: Option<InputDeviceId>,
    /// The input time of the frame the event happened in.
    pub timestamp: Duration,
    /// The input frame the event happened in.
    pub frame: u64,
}

impl acacia_ecs::Event for ActionEvent {}

/// The input time of the frame `snapshot` records.
fn frame_time(snapshot: &FrameInput) -> Duration {
    Duration::try_from_secs_f64(snapshot.timestamp).unwrap_or_default()
}

pub(super) fn publish_action_events(input: &InputState, events: &mut EventWriter<ActionEvent>) {
    let mut phases = Vec::new();
    for user in input.users() {
        let state = input.user(user).expect("allocated user is valid");
        let Some(snapshot) = state.last_snapshot() else {
            continue;
        };
        let mut sources = state
            .pending_action_events
            .iter()
            .filter(|event| event.frame == input.frame && event.phase != ActionPhase::Waiting);
        for action in &snapshot.actions {
            let event = match action.phase {
                ActionPhase::Started => InputActionEvent::Started,
                ActionPhase::Performed => InputActionEvent::Performed,
                ActionPhase::Canceled => InputActionEvent::Canceled,
                ActionPhase::Waiting => continue,
            };
            let source = sources
                .next()
                .filter(|source| source.action_id == action.action_id && source.phase == action.phase);
            phases.push((
                source.map_or(0, |source| source.order),
                ActionEvent {
                    user,
                    action: action.action_id,
                    event,
                    value: action.value.clone(),
                    device: source.and_then(|source| source.device),
                    timestamp: frame_time(snapshot),
                    frame: snapshot.frame,
                },
            ));
        }
    }
    phases.sort_by_key(|(order, _)| *order);
    for (_, event) in phases {
        events.send_current(event);
    }
    for user in input.users() {
        let state = input.user(user).expect("allocated user is valid");
        let Some(snapshot) = state.last_snapshot() else {
            continue;
        };
        for action in &snapshot.actuated {
            events.send_current(ActionEvent {
                user,
                action: action.action_id,
                event: InputActionEvent::Actuated,
                value: action.value.clone(),
                device: state.intent_log.action_device(action.action_id),
                timestamp: frame_time(snapshot),
                frame: snapshot.frame,
            });
        }
    }
}
