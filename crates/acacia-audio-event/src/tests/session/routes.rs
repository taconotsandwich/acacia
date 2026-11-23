use super::*;
use acacia_audio_device::AudioClock;

#[cfg(feature = "ffi")]
#[test]
fn route_changes_keep_their_cause_when_delivered_through_the_c_abi() {
    use crate::ffi::notices::acacia_audio_poll_notices;
    use acacia_scripting_core::FfiAudioNotice;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    acacia_audio_device::session::Session::for_clock(&clock).route_changed(false);
    acacia_audio_device::session::Session::for_clock(&clock).route_changed(true);
    app.update();
    app.update();
    let mut notices = [FfiAudioNotice {
        kind: 0,
        instance: 0,
        index: 0,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
        input_session: 0,
    }; 2];
    let count = enter_world(&mut app.world, |_| {
        // SAFETY: `notices` holds 2 writable notices.
        unsafe { acacia_audio_poll_notices(notices.as_mut_ptr(), 2) }
    })
    .expect("no world is bound");
    assert_eq!(count, 2);
    assert_eq!(
        notices.map(|notice| (notice.kind, notice.index, notice.bar, notice.instance)),
        [(11, 0, 11, 0), (11, 2, 4, 0)]
    );
}
