use super::*;

/// A script that plays an event when it starts, keeps the handle in a field
/// and stops the event three frames later.
#[script]
#[derive(Clone, Default)]
struct HeldEventScript {
    #[field]
    event: AssetRef<AudioEvent>,
    instance: AudioEventInstance,
    frames: u32,
}

impl Start for HeldEventScript {
    fn start(&mut self, ctx: &mut ScriptCtx<'_>) {
        let asset = Assets::load::<AudioEvent>(ctx, self.event).expect("load audio event");
        self.instance = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).expect("play audio event");
    }
}

impl Update for HeldEventScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        self.frames += 1;
        if self.frames == 3 {
            self.instance
                .stop(ctx, AudioFade::IMMEDIATE)
                .expect("stop the held event");
        }
    }
}

#[test]
fn a_script_keeps_the_handle_in_a_field_and_stops_it_frames_later() {
    let (mut rig, event_ref) = rig_with_event();
    rig.harness.attach(
        rig.node,
        HeldEventScript {
            event: event_ref,
            ..Default::default()
        },
    );
    for _ in 0..2 {
        rig.harness.update();
        rig.tick_audio(256);
    }
    let held = rig.harness.script::<HeldEventScript, _>(rig.node, |script, ctx| {
        assert_eq!(script.frames, 2);
        assert!(!script.instance.is_released(ctx));
        assert_eq!(script.instance.state(ctx).unwrap(), EventState::Playing);
        // A prototype clone of the script holds the same instance.
        let prototype = script.clone();
        assert_eq!(prototype.instance, script.instance);
        assert_eq!(prototype.instance.state(ctx).unwrap(), EventState::Playing);
        script.instance
    });
    assert_ne!(held, AudioEventInstance::default());

    rig.harness.update();
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(held.state(ctx).unwrap(), EventState::Stopping);
    });
    rig.tick_audio(256);
    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(held.state(ctx).unwrap(), EventState::Stopped);
        held.release(ctx).unwrap();
        assert!(held.is_released(ctx));
    });
}

#[script(access(call_read(AudioEventInstance), call_write(AudioEventInstance)))]
#[derive(Clone, Default)]
struct DeclaredAudioEventScript {
    #[field]
    event: AssetRef<AudioEvent>,
    instance: AudioEventInstance,
    markers: Vec<String>,
    stops: u32,
}

impl Update for DeclaredAudioEventScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        if self.instance == AudioEventInstance::default() {
            let asset = Assets::load::<AudioEvent>(ctx, self.event).expect("load audio event");
            self.instance = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).expect("play");
            assert_eq!(self.instance.bus(ctx).unwrap().id(), AudioBusId::SFX);
            Audio::set_global_parameter(ctx, "Intensity", 0.9).unwrap();
            assert_eq!(Audio::get_global_parameter(ctx, "Intensity").unwrap(), 0.9);
            self.instance.set_volume(ctx, 0.4).unwrap();
            assert_eq!(self.instance.volume(ctx).unwrap(), 0.4);
            self.instance.on_marker(ctx, Self::heard_marker).unwrap();
            self.instance.on_stopped(ctx, Self::heard_stop).unwrap();
            return;
        }
        if !self.markers.is_empty() && self.stops == 0 && self.instance.state(ctx).unwrap() == EventState::Playing {
            self.instance.stop(ctx, AudioFade::IMMEDIATE).unwrap();
        }
    }
}

impl DeclaredAudioEventScript {
    fn heard_marker(&mut self, ctx: &mut ScriptCtx<'_>, marker: &AudioMarker) {
        // The callback has the context, so it reaches the engine.
        assert!(!self.instance.is_released(ctx));
        self.markers.push(marker.name.clone());
    }

    fn heard_stop(&mut self, _ctx: &mut ScriptCtx<'_>, stopped: &AudioEventStopped) {
        assert_eq!(stopped.event, self.instance);
        self.stops += 1;
    }
}

#[test]
fn a_declared_access_script_drives_an_event_and_its_callbacks_hear_its_notices() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/declared", 48_000);
    let mut def = single_event("declared", "clips/declared");
    def.parameters = vec![AudioEventParameterInfo {
        name: "Intensity".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.1,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    }];
    def.timeline = Timeline {
        markers: vec![Marker {
            name: "Start".into(),
            position_seconds: 0.0,
        }],
        ..Default::default()
    };
    let event_ref = rig.register_event("events/declared", def);

    rig.harness.attach(
        rig.node,
        DeclaredAudioEventScript {
            event: event_ref,
            ..Default::default()
        },
    );
    for _ in 0..8 {
        rig.frame(256);
    }
    rig.deliver();
    rig.harness
        .script::<DeclaredAudioEventScript, _>(rig.node, |script, ctx| {
            assert_eq!(
                ctx.resource::<AudioEvents>().unwrap().global_parameter("Intensity"),
                Some(0.9)
            );
            assert_eq!(script.markers, ["Start"]);
            assert_eq!(script.stops, 1);
            assert_eq!(script.instance.state(ctx).unwrap(), EventState::Stopped);
        });
}
