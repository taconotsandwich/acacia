use acacia_audio_clock::AudioClock;
use acacia_audio_device::AudioNotice;
pub(crate) fn audio_session_watch(
    clock: Option<acacia_ecs::Res<'_, AudioClock>>,
    events: Option<acacia_ecs::ResMut<'_, crate::AudioEvents>>,
    mut notices: acacia_ecs::EventWriter<'_, AudioNotice>,
) {
    if let Some(clock) = clock {
        let dropped =
            events.map(|mut events| move |dropped| events.record_dropped_notices(dropped));
        acacia_audio_io::session::poll_session_notices(&clock.0, dropped, |state| {
            notices.send(AudioNotice::SessionStateChanged(state));
        });
    }
}

#[cfg(test)]
#[path = "tests/session.rs"]
pub(crate) mod tests;
