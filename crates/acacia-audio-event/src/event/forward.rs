//! Stream and device notices enter ECS only; forward them directly to the
//! unified [`acacia_events::EngineEventQueue`]. Clock and playback event notices
//! are published in `audio_event_update` when drained from `AudioEvents`.

use acacia_audio_device::notices::{
    AudioInputDeviceLost, AudioInputPermissionChanged, AudioOutputDeviceChanged, AudioOutputDeviceFailed,
    EngineQueueNotice,
};
use acacia_audio_io::{AudioDeviceListChange, AudioSessionChange};
use acacia_ecs::{Event, EventReader, ResMut};
use acacia_events::EngineEventQueue;

pub(crate) fn audio_notice_forward(
    device_lists: EventReader<'_, AudioDeviceListChange>,
    lost_inputs: EventReader<'_, AudioInputDeviceLost>,
    permissions: EventReader<'_, AudioInputPermissionChanged>,
    output_changes: EventReader<'_, AudioOutputDeviceChanged>,
    output_failures: EventReader<'_, AudioOutputDeviceFailed>,
    sessions: EventReader<'_, AudioSessionChange>,
    mut engine_events: Option<ResMut<'_, EngineEventQueue>>,
) {
    let Some(queue) = engine_events.as_deref_mut() else {
        return;
    };
    // In the order the early-update systems raise them: session, devices,
    // output, then input.
    forward(&sessions, queue);
    forward(&device_lists, queue);
    forward(&output_changes, queue);
    forward(&output_failures, queue);
    forward(&lost_inputs, queue);
    forward(&permissions, queue);
}

fn forward<E: Event + EngineQueueNotice>(notices: &EventReader<'_, E>, queue: &mut EngineEventQueue) {
    for notice in notices.read() {
        notice.publish(queue);
    }
}
