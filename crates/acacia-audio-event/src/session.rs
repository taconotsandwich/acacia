use acacia_audio_clock::AudioClock;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_io::AudioSessionChange;
pub(crate) fn audio_session_watch(
    clock: Option<acacia_ecs::Res<'_, AudioClock>>,
    events: Option<acacia_ecs::ResMut<'_, crate::AudioEvents>>,
    mut changes: acacia_ecs::EventWriter<'_, AudioSessionChange>,
) {
    if let Some(clock) = clock {
        let dropped = events.map(|mut events| move |dropped| events.record_dropped_notices(dropped));
        acacia_audio_io::session::poll_session_notices(&clock.dsp(), dropped, |state| {
            changes.send(state);
        });
    }
}

#[cfg(test)]
#[path = "tests/session.rs"]
pub(crate) mod tests;
