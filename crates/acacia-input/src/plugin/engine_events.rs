use super::InputResource;
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase, ValueShape};

#[cfg(feature = "action-maps")]
use crate::{ActionPhase, InputValue};

impl InputResource {
    /// Publishes newly collected device, scheme, and action events into the unified [`EngineEventQueue`].
    pub fn publish_pending_engine_events(&mut self, queue: &mut EngineEventQueue) {
        if self.published_device_frame != Some(self.frame) {
            self.published_device_frame = Some(self.frame);
            let layouts = &self.layouts;
            let interner = &mut self.interner;
            for change in &self.pending_device_disconnected {
                let layout_id = intern_device_layout(layouts, interner, &change.device_type);
                push_device_event(
                    queue,
                    EventId::INPUT_DEVICE_DISCONNECTED,
                    EventPhase::End,
                    change.device_id.0,
                    layout_id,
                    change.platform_user.map_or(0, |u| u.value()),
                    0,
                    &change.device_name,
                );
            }
            for change in &self.pending_device_connected {
                let layout_id = intern_device_layout(layouts, interner, &change.device_type);
                push_device_event(
                    queue,
                    EventId::INPUT_DEVICE_CONNECTED,
                    EventPhase::Start,
                    change.device_id.0,
                    layout_id,
                    change.platform_user.map_or(0, |u| u.value()),
                    0,
                    &change.device_name,
                );
            }
            #[cfg(feature = "action-maps")]
            for use_event in &self.pending_unpaired_device_uses {
                if let Some(device) = self.known_devices.get(&use_event.device) {
                    let layout_id = intern_device_layout(layouts, interner, &device.layout);
                    push_device_event(
                        queue,
                        EventId::INPUT_UNPAIRED_DEVICE_USE,
                        EventPhase::End,
                        use_event.device.0,
                        layout_id,
                        device.platform_user.map_or(0, |u| u.value()),
                        use_event.control.0 + 1,
                        &device.name,
                    );
                }
            }
        }

        #[cfg(feature = "action-maps")]
        {
            for (user, state) in self.users.iter() {
                let user_index = user.index().unwrap_or(0);
                for change in &state.pending_scheme_changes {
                    if change.frame >= self.engine_scheme_cursor && change.frame < self.frame {
                        let mut draft = EventDraft::new(EventId::INPUT_SCHEME_CHANGED, EventPhase::End);
                        draft.value_shape = Some(ValueShape::List);
                        draft.source_id = u64::from(user_index);
                        let old = change.old_scheme.as_deref().unwrap_or("");
                        let new = change.new_scheme.as_str();
                        queue.push_with_arena(draft, |arena| arena.write_str(old) && arena.write_str(new));
                    }
                }
            }
            self.engine_scheme_cursor = self.frame;

            if self.published_action_frame != Some(self.frame) {
                self.published_action_frame = Some(self.frame);
                for (user, state) in self.users.iter() {
                    let Some(user_index) = user.index() else {
                        continue;
                    };
                    let Some(snapshot) = state.last_snapshot() else {
                        continue;
                    };
                    for action in &snapshot.actions {
                        let Some(event_phase) = action_phase_to_event_phase(action.phase) else {
                            continue;
                        };
                        push_action_event(
                            queue,
                            EventId::INPUT_ACTION,
                            event_phase,
                            user_index,
                            action.action_id.0,
                            action.phase,
                            false,
                            &action.value,
                            snapshot.timestamp,
                            snapshot.frame,
                        );
                    }
                    for action in &snapshot.actuated {
                        push_action_event(
                            queue,
                            EventId::INPUT_ACTION_ACTUATED,
                            EventPhase::Update,
                            user_index,
                            action.action_id.0,
                            action.phase,
                            true,
                            &action.value,
                            snapshot.timestamp,
                            snapshot.frame,
                        );
                    }
                }
            }
        }
    }
}

fn intern_device_layout(
    layouts: &crate::layout::LayoutTable,
    interner: &mut acacia_input_core::ControlPathInterner,
    layout: &str,
) -> u32 {
    if layouts.get(layout).is_some() {
        interner.intern(layout) + 1
    } else {
        0
    }
}

#[allow(clippy::too_many_arguments)]
fn push_device_event(
    queue: &mut EngineEventQueue,
    id: EventId,
    phase: EventPhase,
    device_id: u32,
    layout_id: u32,
    platform_user: u64,
    control_id: u32,
    name: &str,
) {
    let mut draft = EventDraft::new(id, phase);
    draft.value_shape = Some(ValueShape::List);
    draft.source_id = u64::from(device_id);
    draft.target_id = u64::from(layout_id);
    draft.subject_u64 = platform_user;
    draft.u32_0 = control_id;
    queue.push_with_arena(draft, |arena| arena.write_str(name));
}

#[cfg(feature = "action-maps")]
pub(super) fn push_rebind_finished(queue: &mut EngineEventQueue, event: &crate::InputRebindFinished) {
    let canceled = matches!(
        event.status,
        crate::rebind::InputRebindStatus::Canceled | crate::rebind::InputRebindStatus::TimedOut
    );
    let phase = if canceled { EventPhase::Cancel } else { EventPhase::End };
    let mut draft = EventDraft::new(EventId::INPUT_REBIND, phase);
    draft.value_shape = Some(ValueShape::List);
    draft.source_id = u64::from(event.rebind.user().index().unwrap_or(0));
    draft.target_id = event.rebind.id();
    draft.u32_0 = match &event.status {
        crate::rebind::InputRebindStatus::Listening => 0,
        crate::rebind::InputRebindStatus::Completed { .. } => 1,
        crate::rebind::InputRebindStatus::Canceled => 2,
        crate::rebind::InputRebindStatus::TimedOut => 3,
        crate::rebind::InputRebindStatus::Rejected { .. } => 4,
    };
    queue.push(draft);
}

#[cfg(feature = "action-maps")]
fn action_phase_to_event_phase(phase: ActionPhase) -> Option<EventPhase> {
    match phase {
        ActionPhase::Started => Some(EventPhase::Start),
        ActionPhase::Performed => Some(EventPhase::Update),
        ActionPhase::Canceled => Some(EventPhase::Cancel),
        ActionPhase::Waiting => None,
    }
}

#[cfg(feature = "action-maps")]
const fn action_phase_byte(phase: ActionPhase) -> u8 {
    match phase {
        ActionPhase::Waiting => 0,
        ActionPhase::Started => 1,
        ActionPhase::Performed => 2,
        ActionPhase::Canceled => 3,
    }
}

#[cfg(feature = "action-maps")]
#[allow(clippy::too_many_arguments)]
fn push_action_event(
    queue: &mut EngineEventQueue,
    event_id: EventId,
    event_phase: EventPhase,
    user_index: u32,
    action_id: u64,
    action_phase: ActionPhase,
    is_actuated: bool,
    value: &InputValue,
    timestamp: f64,
    snapshot_frame: u64,
) {
    let parts = value.ffi_parts();
    let mut draft = EventDraft::new(event_id, event_phase);
    draft.value_shape = Some(ValueShape::List);
    draft.source_id = u64::from(user_index);
    draft.target_id = action_id;
    draft.subject_u64 = parts.custom_type_id;
    draft.u64_aux = parts.custom_schema_hash;
    draft.f64_0 = timestamp;
    draft.flags = u32::from(parts.value_type)
        | (u32::from(action_phase_byte(action_phase)) << 8)
        | (u32::from(is_actuated) << 16)
        | (u32::from(parts.custom_actuated) << 24);
    draft.u32_0 = snapshot_frame as u32;
    draft.u32_1 = (snapshot_frame >> 32) as u32;
    draft.f32_0 = parts.values[0];
    draft.f32_1 = parts.values[1];
    draft.f32_2 = parts.values[2];
    draft.f32_3 = parts.values[3];
    draft.f32_4 = parts.values[4];
    draft.f32_5 = parts.values[5];
    draft.f32_6 = parts.values[6];
    if parts.payload.is_empty() {
        queue.push(draft);
    } else {
        queue.push_with_arena(draft, |arena| arena.write_bytes(parts.payload));
    }
}
