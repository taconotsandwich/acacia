use super::*;

#[test]
fn markers_and_the_stop_reach_the_callbacks_of_their_instance_only() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/music", 48_000);
    let mut def = single_event("music", "clips/music");
    def.timeline = Timeline {
        markers: vec![
            Marker {
                name: "Intro".into(),
                position_seconds: 0.0,
            },
            Marker {
                name: "Chorus".into(),
                position_seconds: 0.5,
            },
        ],
        ..Default::default()
    };
    let event_ref = rig.register_event("events/music", def);

    let (heard, silent) = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();
        let heard = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).unwrap();
        let silent = Audio::create_event(ctx, &asset).unwrap();
        (heard, silent)
    });

    let mut markers = Vec::new();
    let mut stops = Vec::new();
    let poll = |rig: &mut ScriptEventRig, markers: &mut Vec<AudioMarker>, stops: &mut Vec<AudioEventStopped>| {
        rig.harness.ctx(rig.node, |ctx| {
            heard
                .on_marker(ctx, |ctx, marker| {
                    // The callback has the context, so it reaches the engine.
                    assert!(!heard.is_released(ctx));
                    markers.push(marker.clone());
                })
                .unwrap();
            heard.on_stopped(ctx, |_, stopped| stops.push(*stopped)).unwrap();
            silent
                .on_marker(ctx, |_, _| panic!("a marker of another instance"))
                .unwrap();
            silent
                .on_stopped(ctx, |_, _| panic!("a stop of another instance"))
                .unwrap();
        });
    };
    for _ in 0..3 {
        rig.tick_audio(256);
        poll(&mut rig, &mut markers, &mut stops);
    }
    assert_eq!(
        markers,
        [AudioMarker {
            name: "Intro".into(),
            position: 0.0,
        }]
    );
    assert_eq!(stops, []);

    // A crossing is read for one frame: polled again without an audio update
    // in between, it is still this frame's batch, and gone after the next.
    poll(&mut rig, &mut markers, &mut stops);
    assert_eq!(markers.len(), 1);

    // Released while it stops, the instance still reports its stop.
    rig.harness.ctx(rig.node, |ctx| {
        heard.stop(ctx, AudioFade::NONE).unwrap();
        heard.release(ctx).unwrap();
    });
    for _ in 0..4 {
        rig.tick_audio(256);
        poll_released(&mut rig, heard, &mut stops);
    }
    assert_eq!(stops, [AudioEventStopped { event: heard }]);
    rig.harness
        .ctx(rig.node, |ctx| assert!(stops[0].event.is_released(ctx)));
}

/// Polls the stop of `instance`, which a script already released.
fn poll_released(rig: &mut ScriptEventRig, instance: AudioEventInstance, stops: &mut Vec<AudioEventStopped>) {
    rig.harness.ctx(rig.node, |ctx| {
        instance.on_stopped(ctx, |_, stopped| stops.push(*stopped)).unwrap();
    });
}

#[test]
fn a_programmer_request_reaches_the_callback_of_its_event_asset() {
    let mut rig = ScriptEventRig::new();
    let clip_ref = rig.register_clip("clips/voice", 4_096);
    let dialogue_ref = rig.register_event(
        "events/dialogue",
        base_event("dialogue", "Voice", Instrument::Programmer { name: "line_1".into() }),
    );
    let other_ref = rig.register_event(
        "events/other",
        base_event("other", "Voice", Instrument::Programmer { name: "line_2".into() }),
    );

    let instance = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, dialogue_ref).unwrap();
        Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).unwrap()
    });
    let mut answered = Vec::new();
    for _ in 0..3 {
        rig.tick_audio(256);
        rig.harness.ctx(rig.node, |ctx| {
            let other = Assets::load::<AudioEvent>(ctx, other_ref).unwrap();
            Audio::register_programmer_callback(ctx, &other, |_, _| panic!("a request of another event asset"))
                .unwrap();
            let asset = Assets::load::<AudioEvent>(ctx, dialogue_ref).unwrap();
            let clip = Assets::load::<AudioClip>(ctx, clip_ref).unwrap();
            Audio::register_programmer_callback(ctx, &asset, |ctx, requesting| {
                requesting.set_programmer_clip(ctx, &clip).unwrap();
                answered.push(requesting);
            })
            .unwrap();
        });
    }
    assert_eq!(answered, [instance]);
    for _ in 0..2 {
        rig.tick_audio(256);
    }
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(instance.error(ctx).unwrap(), None);
        assert_eq!(instance.state(ctx).unwrap(), EventState::Playing);
        assert!(
            ctx.resource::<AudioEvents>()
                .unwrap()
                .instance(engine_id(instance))
                .unwrap()
                .programmer_clip
                .is_some()
        );
    });
}
