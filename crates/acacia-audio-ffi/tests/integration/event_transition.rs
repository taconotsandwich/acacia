use super::*;
use acacia_audio_ffi::ffi_types::FfiAudioTransitionStatus;

#[test]
fn transition_status_preserves_optional_values_and_reports_invalid_reads() {
    let (mut world, _) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let mut out = FfiAudioTransitionStatus {
        destination_seconds: -1.0,
        start_sample: 123,
        phase: 255,
        late_policy: 255,
        has_start_sample: 255,
        cancellation_requested: 255,
    };
    let id = enter_world(&mut world, |_| {
        let asset = configured_asset(|definition| {
            definition.timeline.markers.push(Marker {
                name: "cue".into(),
                position_seconds: 0.5,
            });
            definition.timeline.transitions.push(EventTransition {
                name: "jump".into(),
                instrument: None,
                bridge_seconds: None,
                destination: TransitionDestination::Marker {
                    name: "cue".into(),
                    offset_seconds: 0.125,
                },
                source_region: None,
                conditions: Vec::new(),
                automatic: false,
                quantization: Quantization::NextBeat,
                fade: Fade::NONE,
                late_policy: TransitionLatePolicy::KeepDeadline,
            });
        });
        let id = create(asset);
        assert_eq!(acacia_audio_event_cancel_transition(id), 0);
        assert_eq!(acacia_audio_event_cancel_transition(u32::MAX), -1);
        release_asset_handle(asset).unwrap();
        assert_eq!(
            acacia_audio_event_get_transition_status(id, Out::from(&mut out)),
            0
        );
        assert_eq!(out.destination_seconds, -1.0);
        assert_eq!(
            acacia_audio_event_get_transition_status(id, Out::null()),
            -1
        );
        assert_eq!(
            acacia_audio_event_get_transition_status(u32::MAX, Out::from(&mut out)),
            -1
        );
        assert_eq!(out.start_sample, 123);
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        // SAFETY: the name points at its 4 bytes.
        let status =
            unsafe { acacia_audio_event_trigger_transition(id, b"jump".as_ptr(), 4, u8::MAX) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_get_transition_status(id, Out::from(&mut out)),
            1
        );
        assert_eq!(out.phase, TransitionPhase::Preparing as u8);
        assert_eq!(out.late_policy, TransitionLatePolicy::KeepDeadline as u8);
        assert_eq!(out.destination_seconds, 0.625);
        assert_eq!((out.has_start_sample, out.start_sample), (0, 0));
        assert_eq!(acacia_audio_event_cancel_transition(id), 1);
        assert_eq!(
            acacia_audio_event_get_transition_status(id, Out::from(&mut out)),
            1
        );
        assert_eq!(out.cancellation_requested, 1);
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(acacia_audio_event_cancel_transition(id), -1);
        assert_eq!(
            acacia_audio_event_get_transition_status(id, Out::from(&mut out)),
            -1
        );
        assert_eq!(out.destination_seconds, 0.625);
        id
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_event_get_transition_status(id, Out::from(&mut out)),
        -1
    );
}
