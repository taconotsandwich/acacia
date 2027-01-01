//! Transitions and the handles of nested events.

use super::*;

#[test]
fn transitions_and_nested_child_and_parent_handles() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/loop", 48_000);

    let mut child_def = single_event("child", "clips/loop");
    child_def.timeline = Timeline {
        markers: vec![Marker {
            name: "Bridge".into(),
            position_seconds: 0.25,
        }],
        transitions: vec![EventTransition {
            name: "to_bridge".into(),
            source_region: None,
            conditions: Vec::new(),
            destination: TransitionDestination::Marker {
                name: "Bridge".into(),
                offset_seconds: 0.0,
            },
            quantization: Quantization::NextBar,
            fade: AudioFade::linear(0.05),
            late_policy: AudioTransitionLatePolicy::WaitForReady,
            automatic: false,
            instrument: None,
            bridge_seconds: None,
        }],
        ..Default::default()
    };
    rig.register_event("events/child", child_def);

    let parent_def = base_event(
        "parent",
        "Music",
        Instrument::Nested {
            event: "events/child".into(),
            parameters: Default::default(),
            inherit_bus: false,
            inherit_parameters: false,
        },
    );
    let parent_ref = rig.register_event("events/parent", parent_def);

    let parent = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, parent_ref).unwrap();
        let parent = Audio::create_event(ctx, &asset).unwrap();
        assert!(!parent.inherit_bus(ctx).unwrap());
        parent.set_inherit_bus(ctx, true).unwrap();
        assert!(parent.inherit_bus(ctx).unwrap());
        assert!(!parent.inherit_parameters(ctx).unwrap());
        parent.set_inherit_parameters(ctx, true).unwrap();
        assert!(parent.inherit_parameters(ctx).unwrap());
        assert!(parent.child(ctx).unwrap().is_none());
        assert!(parent.parent(ctx).unwrap().is_none());
        parent.start(ctx, Quantization::Immediate).unwrap();
        parent
    });

    // Tick once so the nested child spawns.
    rig.tick_audio(256);

    rig.harness.ctx(rig.node, |ctx| {
        let child = parent.child(ctx).unwrap().expect("nested child spawned");
        assert_ne!(child, parent);
        assert!(child.is_runtime_owned(ctx).unwrap());
        assert_eq!(child.asset_reference(ctx).unwrap(), "events/child");
        assert_eq!(child.bus(ctx).unwrap().id(), AudioBusId::MUSIC);
        assert_eq!(child.parent(ctx).unwrap(), Some(parent));

        // Trigger and cancel a transition on the playing child.
        child
            .trigger_transition(ctx, "to_bridge", Some(AudioTransitionLatePolicy::KeepDeadline))
            .unwrap();
        let status = child.transition(ctx).unwrap().expect("transition status");
        assert_eq!(status.phase, AudioTransitionPhase::Preparing);
        assert_eq!(status.late_policy, AudioTransitionLatePolicy::KeepDeadline);
        assert!(child.cancel_transition(ctx).unwrap());
        assert!(child.trigger_transition(ctx, "missing", None).is_err());

        // The engine owns the child: releasing its handle releases nothing.
        child.release(ctx).unwrap();
        assert!(!child.is_released(ctx));
        assert!(!parent.is_released(ctx));
    });

    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        let child = parent.child(ctx).unwrap().expect("the child plays on");
        // The parent's handle from the child is the parent's own.
        child
            .parent(ctx)
            .unwrap()
            .expect("child knows parent")
            .release(ctx)
            .unwrap();
        assert!(parent.is_released(ctx));
    });
}
