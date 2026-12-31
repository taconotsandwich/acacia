//! Stored callbacks: registered once by a script method, called for every
//! notice in the early update after the audio update that raised it, and
//! ended by a release, by the engine or with the script instance.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

/// Plays its event when it starts and keeps what its callbacks heard, in
/// the order they were called.
#[script]
#[derive(Clone, Default)]
struct NoticeScript {
    #[field]
    event: AssetRef<AudioEvent>,
    #[field]
    clip: AssetRef<AudioClip>,
    instance: AudioEventInstance,
    heard: Vec<String>,
    stops: Vec<AudioEventStopped>,
    requests: Vec<AudioEventInstance>,
    extra: AudioSubscription,
}

impl Start for NoticeScript {
    fn start(&mut self, ctx: &mut ScriptCtx<'_>) {
        let asset = Assets::load::<AudioEvent>(ctx, self.event).expect("load audio event");
        self.instance = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).expect("play audio event");
    }
}

impl NoticeScript {
    fn marker(&mut self, _ctx: &mut ScriptCtx<'_>, marker: &AudioMarker) {
        self.heard.push(format!("marker {}", marker.name));
    }

    fn marker_again(&mut self, _ctx: &mut ScriptCtx<'_>, marker: &AudioMarker) {
        self.heard.push(format!("again {}", marker.name));
    }

    fn stopped(&mut self, _ctx: &mut ScriptCtx<'_>, stopped: &AudioEventStopped) {
        self.heard.push("stopped".into());
        self.stops.push(*stopped);
    }

    fn release_instance(&mut self, ctx: &mut ScriptCtx<'_>, marker: &AudioMarker) {
        self.heard.push(format!("release at {}", marker.name));
        self.instance.release(ctx).expect("a callback releases its instance");
    }

    fn release_extra(&mut self, ctx: &mut ScriptCtx<'_>, marker: &AudioMarker) {
        self.heard.push(format!("unsubscribe at {}", marker.name));
        self.extra.release(ctx).expect("a callback releases a subscription");
    }

    fn register_more(&mut self, ctx: &mut ScriptCtx<'_>, marker: &AudioMarker) {
        self.heard.push(format!("register at {}", marker.name));
        self.instance
            .on_marker(ctx, Self::marker_again)
            .expect("a callback registers a callback");
    }

    fn refuse(&mut self, _ctx: &mut ScriptCtx<'_>, marker: &AudioMarker) {
        panic!("NoticeScript refuses {}", marker.name);
    }

    fn answer(&mut self, ctx: &mut ScriptCtx<'_>, requesting: AudioEventInstance) {
        let clip = Assets::load::<AudioClip>(ctx, self.clip).expect("load the programmer clip");
        requesting
            .set_programmer_clip(ctx, &clip)
            .expect("answer the programmer request");
        self.requests.push(requesting);
    }

    fn other_asset(&mut self, _ctx: &mut ScriptCtx<'_>, _requesting: AudioEventInstance) {
        panic!("a request of another event asset");
    }
}

/// An event whose timeline crosses `A` at its start, `B` after 2,400 frames
/// and `C` after 4,800.
fn marker_event(rig: &mut ScriptEventRig) -> AssetRef<AudioEvent> {
    rig.register_clip("clips/music", 48_000);
    let mut def = single_event("music", "clips/music");
    def.timeline = Timeline {
        markers: [("A", 0.0), ("B", 0.05), ("C", 0.1)]
            .into_iter()
            .map(|(name, position_seconds)| Marker {
                name: name.into(),
                position_seconds,
            })
            .collect(),
        ..Default::default()
    };
    rig.register_event("events/music", def)
}

/// A new node whose `NoticeScript` started and plays `event`.
fn playing(rig: &mut ScriptEventRig, event: AssetRef<AudioEvent>) -> acacia_core::Entity {
    let node = rig.harness.spawn();
    rig.harness.attach(
        node,
        NoticeScript {
            event,
            ..Default::default()
        },
    );
    rig.harness.update();
    node
}

/// Audio updates that cross `A` of a [`marker_event`] and no later marker,
/// with no early update after them.
fn cross_first_marker(rig: &mut ScriptEventRig) {
    for _ in 0..3 {
        rig.update_audio(256);
    }
}

/// Frames that play a [`marker_event`] past `C`.
fn play_past_markers(rig: &mut ScriptEventRig) {
    for _ in 0..12 {
        rig.frame(1_024);
    }
}

fn heard(rig: &mut ScriptEventRig, node: acacia_core::Entity) -> Vec<String> {
    rig.harness
        .script::<NoticeScript, _>(node, |script, _| script.heard.clone())
}

fn instance_of(rig: &mut ScriptEventRig, node: acacia_core::Entity) -> AudioEventInstance {
    rig.harness.script::<NoticeScript, _>(node, |script, _| script.instance)
}

fn registrations(rig: &mut ScriptEventRig) -> usize {
    rig.harness.ctx(rig.node, |ctx| {
        ctx.resource::<AudioEvents>().unwrap().script_callback_count()
    })
}

#[test]
fn every_notice_reaches_a_script_that_never_touches_its_instance_again() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    let bystander = playing(&mut rig, event);
    for listener in [node, bystander] {
        rig.harness.script::<NoticeScript, _>(listener, |script, ctx| {
            script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
            script.instance.on_stopped(ctx, NoticeScript::stopped).unwrap();
        });
    }
    assert_eq!(registrations(&mut rig), 4);

    play_past_markers(&mut rig);
    assert_eq!(heard(&mut rig, node), ["marker A", "marker B", "marker C"]);

    let instance = instance_of(&mut rig, node);
    rig.harness
        .ctx(rig.node, |ctx| instance.stop(ctx, AudioFade::IMMEDIATE).unwrap());
    for _ in 0..4 {
        rig.frame(256);
    }
    assert_eq!(heard(&mut rig, node), ["marker A", "marker B", "marker C", "stopped"]);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        assert_eq!(script.stops, [AudioEventStopped { event: instance }]);
        assert!(!instance.is_released(ctx), "a stop releases nothing");
    });
    // The stop of one instance is told to its own callbacks only, and a
    // stopped instance keeps its registrations for its next start.
    assert_eq!(heard(&mut rig, bystander), ["marker A", "marker B", "marker C"]);
    assert_eq!(registrations(&mut rig), 4);
}

#[test]
fn a_notice_waits_for_the_early_update_after_the_audio_update() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
    });

    cross_first_marker(&mut rig);
    rig.harness.update();
    assert_eq!(heard(&mut rig, node), [] as [&str; 0], "the update calls no script");
    rig.deliver();
    assert_eq!(heard(&mut rig, node), ["marker A"]);
    rig.deliver();
    assert_eq!(heard(&mut rig, node), ["marker A"], "a notice is told once");
}

#[test]
fn callbacks_of_one_notice_run_in_registration_order_and_a_method_registered_twice_runs_twice() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    let (first, second) = rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        let first = script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
        script.instance.on_marker(ctx, NoticeScript::marker_again).unwrap();
        let second = script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
        (first, second)
    });
    assert_ne!(first, second);
    assert_ne!(first, AudioSubscription::default());

    cross_first_marker(&mut rig);
    rig.deliver();
    assert_eq!(heard(&mut rig, node), ["marker A", "again A", "marker A"]);
}

#[test]
fn a_released_subscription_is_called_no_more() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.extra = script.instance.on_marker(ctx, NoticeScript::marker_again).unwrap();
        script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
    });
    cross_first_marker(&mut rig);
    rig.deliver();
    assert_eq!(heard(&mut rig, node), ["again A", "marker A"]);

    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.extra.release(ctx).unwrap();
        // Releasing again changes nothing, as disposing twice does.
        script.extra.release(ctx).unwrap();
        script.heard.clear();
    });
    assert_eq!(registrations(&mut rig), 1);
    play_past_markers(&mut rig);
    assert_eq!(heard(&mut rig, node), ["marker B", "marker C"]);
}

#[test]
fn a_subscription_released_during_a_notice_is_skipped_for_it() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.instance.on_marker(ctx, NoticeScript::release_extra).unwrap();
        script.extra = script.instance.on_marker(ctx, NoticeScript::marker_again).unwrap();
        script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
    });
    cross_first_marker(&mut rig);
    rig.deliver();
    assert_eq!(heard(&mut rig, node), ["unsubscribe at A", "marker A"]);
}

#[test]
fn a_callback_registered_during_a_notice_waits_for_the_next_one() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.instance.on_marker(ctx, NoticeScript::register_more).unwrap();
    });
    play_past_markers(&mut rig);
    assert_eq!(
        heard(&mut rig, node),
        [
            "register at A",
            "register at B",
            "again B",
            "register at C",
            "again C",
            "again C"
        ]
    );
}

#[test]
fn a_callback_that_releases_its_instance_ends_every_callback_of_it() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.instance.on_marker(ctx, NoticeScript::release_instance).unwrap();
        script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
        script.instance.on_stopped(ctx, NoticeScript::stopped).unwrap();
    });
    play_past_markers(&mut rig);
    rig.deliver();
    // The instance plays out, and none of it reaches the script that gave
    // it back: not the callback registered after the releasing one, no later
    // marker and no stop.
    assert_eq!(heard(&mut rig, node), ["release at A"]);
    assert_eq!(registrations(&mut rig), 0);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        assert!(script.instance.is_released(ctx));
        assert!(is_released_error(script.instance.on_marker(ctx, NoticeScript::marker)));
        assert!(is_released_error(
            script.instance.on_stopped(ctx, NoticeScript::stopped)
        ));
    });
}

#[test]
fn an_instance_the_engine_released_tells_its_stop_and_then_drops_its_callbacks() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/loop", 48_000);
    rig.register_event("events/child", single_event("child", "clips/loop"));
    let parent_ref = rig.register_event(
        "events/parent",
        base_event(
            "parent",
            "Music",
            Instrument::Nested {
                event: "events/child".into(),
                parameters: Default::default(),
                inherit_bus: false,
                inherit_parameters: false,
            },
        ),
    );
    let node = playing(&mut rig, parent_ref);
    rig.frame(256);
    let (parent, child) = rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        let child = script.instance.child(ctx).unwrap().expect("nested child spawned");
        child.on_stopped(ctx, NoticeScript::stopped).unwrap();
        child.on_marker(ctx, NoticeScript::marker).unwrap();
        (script.instance, child)
    });
    assert_eq!(registrations(&mut rig), 2);

    rig.harness
        .ctx(rig.node, |ctx| parent.stop(ctx, AudioFade::IMMEDIATE).unwrap());
    for _ in 0..4 {
        rig.frame(256);
    }
    rig.deliver();
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        assert!(child.is_released(ctx));
        assert_eq!(script.heard, ["stopped"]);
        assert_eq!(script.stops, [AudioEventStopped { event: child }]);
        assert!(script.stops[0].event.is_released(ctx));
    });
    assert_eq!(registrations(&mut rig), 0);
}

#[test]
fn a_destroyed_script_instance_is_never_called_and_its_callbacks_are_dropped() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    let survivor = playing(&mut rig, event);
    let doomed = rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.instance.on_marker(ctx, NoticeScript::refuse).unwrap();
        script.instance.on_stopped(ctx, NoticeScript::stopped).unwrap();
        let asset = Assets::load::<AudioEvent>(ctx, script.event).unwrap();
        Audio::register_programmer_callback(ctx, &asset, NoticeScript::other_asset).unwrap();
        script.instance
    });
    rig.harness.script::<NoticeScript, _>(survivor, |script, ctx| {
        script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
    });
    assert_eq!(registrations(&mut rig), 4);

    // The marker of both instances is raised, and the first script goes
    // before the early update that would call its refusing callback.
    cross_first_marker(&mut rig);
    rig.harness.destroy(node);
    rig.deliver();
    assert_eq!(heard(&mut rig, survivor), ["marker A"]);
    // What the destroyed script registered is gone, whatever it was for; its
    // instance plays on, as nothing released it.
    assert_eq!(registrations(&mut rig), 1);
    rig.harness.ctx(rig.node, |ctx| {
        assert!(!doomed.is_released(ctx));
        assert_eq!(doomed.state(ctx).unwrap(), EventState::Playing);
    });
}

#[test]
fn a_panic_in_a_callback_is_a_script_fault_and_the_other_callbacks_still_run() {
    let mut rig = ScriptEventRig::new();
    let event = marker_event(&mut rig);
    let node = playing(&mut rig, event);
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        script.instance.on_marker(ctx, NoticeScript::refuse).unwrap();
        script.instance.on_marker(ctx, NoticeScript::marker).unwrap();
    });
    cross_first_marker(&mut rig);
    let raised = catch_unwind(AssertUnwindSafe(|| rig.deliver()));
    let message = *raised
        .expect_err("the fault fails the harness call")
        .downcast::<String>()
        .unwrap();
    assert!(message.contains("faulted in audio marker callback on "), "{message}");
    assert_eq!(heard(&mut rig, node), ["marker A"]);
    assert_eq!(registrations(&mut rig), 2, "a fault ends no registration");
}

#[test]
fn a_callback_is_registered_by_a_script_instance_on_a_live_instance() {
    let (mut rig, event_ref) = rig_with_event();
    let live = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();
        let live = Audio::create_event(ctx, &asset).unwrap();
        // This context runs no script instance, so it has no method to bind.
        for refused in [
            live.on_marker(ctx, no_marker),
            live.on_stopped(ctx, no_stop),
            Audio::register_programmer_callback(ctx, &asset, no_request),
        ] {
            assert!(matches!(
                refused,
                Err(AudioError::InvalidEvent(message))
                    if message == "an audio callback is registered by a running script instance"
            ));
        }
        live
    });
    assert_eq!(registrations(&mut rig), 0);

    let node = playing(&mut rig, event_ref);
    rig.harness.script::<NoticeScript, _>(node, |_, ctx| {
        let subscription = live.on_marker(ctx, NoticeScript::marker).unwrap();
        live.release(ctx).unwrap();
        // The release ended it; releasing it again is still no error.
        subscription.release(ctx).unwrap();
        assert!(is_released_error(live.on_marker(ctx, NoticeScript::marker)));
        assert!(is_released_error(live.on_stopped(ctx, NoticeScript::stopped)));
    });
    assert_eq!(registrations(&mut rig), 0);
}

#[test]
fn a_subscription_of_another_world_releases_nothing_here() {
    let mut first = ScriptEventRig::new();
    let first_event = marker_event(&mut first);
    let first_node = playing(&mut first, first_event);
    let mut second = ScriptEventRig::new();
    let second_event = marker_event(&mut second);
    let second_node = playing(&mut second, second_event);
    let subscribe = |rig: &mut ScriptEventRig, node| {
        rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
            script.instance.on_marker(ctx, NoticeScript::marker).unwrap()
        })
    };
    let foreign = subscribe(&mut first, first_node);
    let local = subscribe(&mut second, second_node);
    // Both worlds count their subscriptions from one.
    assert_ne!(foreign, local);
    second.harness.ctx(second.node, |ctx| foreign.release(ctx).unwrap());
    assert_eq!(registrations(&mut second), 1);
    second.harness.ctx(second.node, |ctx| local.release(ctx).unwrap());
    assert_eq!(registrations(&mut second), 0);
    assert_eq!(registrations(&mut first), 1);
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

    let node = rig.harness.spawn();
    rig.harness.attach(
        node,
        NoticeScript {
            event: dialogue_ref,
            clip: clip_ref,
            ..Default::default()
        },
    );
    rig.harness.update();
    let (instance, subscription) = rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        let other = Assets::load::<AudioEvent>(ctx, other_ref).unwrap();
        Audio::register_programmer_callback(ctx, &other, NoticeScript::other_asset).unwrap();
        let asset = Assets::load::<AudioEvent>(ctx, script.event).unwrap();
        let subscription = Audio::register_programmer_callback(ctx, &asset, NoticeScript::answer).unwrap();
        (script.instance, subscription)
    });

    for _ in 0..5 {
        rig.frame(256);
    }
    rig.harness.script::<NoticeScript, _>(node, |script, ctx| {
        assert_eq!(script.requests, [instance]);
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
        subscription.release(ctx).unwrap();
    });
    assert_eq!(registrations(&mut rig), 1);
}
