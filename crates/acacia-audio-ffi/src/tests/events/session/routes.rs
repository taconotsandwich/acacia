use super::*;
use acacia_audio_clock::AudioClock;

#[test]
fn route_changes_keep_their_cause_when_delivered_through_the_c_abi() {
    use crate::events::notices::drain_audio_engine_events;
    use acacia_events::EventId;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().dsp().clone();
    acacia_audio_io::session::Session::for_clock(&clock).route_changed(false);
    acacia_audio_io::session::Session::for_clock(&clock).route_changed(true);
    app.update();
    app.update();
    let (notices, _) = enter_world(&mut app.world, |_| drain_audio_engine_events()).expect("no world is bound");
    assert_eq!(notices.len(), 2);
    assert!(
        notices
            .iter()
            .all(|n| n.event_id == EventId::AUDIO_SESSION_STATE_CHANGED.0)
    );
    assert_eq!(
        notices
            .iter()
            .map(|notice| (11u32, notice.u32_0, notice.u32_1, notice.u32_2))
            .collect::<Vec<_>>(),
        [(11, 0, 11, 0), (11, 2, 4, 0)]
    );
}
