//! Stream and device notices enter ECS only; forward them directly to the
//! unified [`acacia_events::EngineEventQueue`]. Clock and playback event notices
//! are published in `audio_event_update` when drained from `AudioEvents`.

use acacia_audio_clock::BeatClock;
use acacia_audio_device::AudioNotice;
use acacia_audio_device::notices::publish_notice_to_engine_queue;
use acacia_ecs::{EventReader, Res, ResMut};
use acacia_events::EngineEventQueue;

pub(crate) fn audio_notice_forward(
    notices: EventReader<'_, AudioNotice>,
    beat: Option<Res<'_, BeatClock>>,
    mut engine_events: Option<ResMut<'_, EngineEventQueue>>,
) {
    let Some(queue) = engine_events.as_deref_mut() else {
        return;
    };
    let sample_rate = beat.as_ref().map_or(0, |clock| clock.sample_rate());
    for notice in notices.read() {
        if matches!(
            notice,
            AudioNotice::DeviceListChanged(_)
                | AudioNotice::InputDeviceLost { .. }
                | AudioNotice::InputPermission(_)
                | AudioNotice::OutputDeviceChanged
                | AudioNotice::OutputDeviceFailed
                | AudioNotice::SessionStateChanged(_)
        ) {
            publish_notice_to_engine_queue(queue, notice, sample_rate, None, false);
        }
    }
}
