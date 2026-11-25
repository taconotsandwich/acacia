use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioNotice;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;
use acacia_audio_event_model::TimelineAction;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

fn action(position_seconds: f32, value: f32) -> TimelineAction {
    TimelineAction {
        position_seconds,
        command: EventCommand::SetGlobalParameter {
            parameter: "cue".into(),
            value,
        },
    }
}

fn source(actions: Vec<TimelineAction>) -> AudioEventDefinition {
    let mut data = definition(Instrument::Single {
        clip: "tone".into(),
    });
    data.max_instances = 16;
    data.parameters.push(ParameterDefinition {
        name: "cue".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 10.0,
            default: 0.0,
        },
        flags: ParameterFlags::GLOBAL,
    });
    data.timeline.actions = actions;
    data
}

fn begin(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

fn pending(h: &mut Harness, path: &str) -> Handle<AudioEventDefinition> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    h.definitions.insert(path.into(), handle.clone());
    handle
}

fn launch(position_seconds: f32, path: &str) -> TimelineAction {
    TimelineAction {
        position_seconds,
        command: EventCommand::StartEvent {
            event: path.into(),
            parameters: Default::default(),
        },
    }
}

fn target() -> AudioEventDefinition {
    let mut target = definition(Instrument::Programmer {
        name: "target".into(),
    });
    target.name = "target".into();
    target.max_instances = 16;
    target
}

#[test]
fn rendered_actions_are_ordered_once_and_do_not_leak_as_marker_notices() {
    let mut h = Harness::new(32);
    h.clip("tone", 12_000);
    let mut data = source(vec![
        action(0.0, 1.0),
        action(0.125, 2.0),
        action(0.125, 3.0),
        action(0.24, 4.0),
    ]);
    data.timeline.markers.push(Marker {
        name: "cue".into(),
        position_seconds: 0.125,
    });
    let id = begin(&mut h, data);
    assert_eq!(h.events.global_parameter("cue"), Some(0.0));
    h.render(1);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(1.0));
    h.events.set_global_parameter("cue", 0.0).unwrap();
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(0.0));
    h.render(6_000);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(3.0));
    let markers: Vec<_> = h
        .events
        .drain_notices()
        .filter_map(|notice| match notice {
            AudioNotice::Marker {
                event,
                marker,
                dsp_sample,
            } => Some((event, marker, dsp_sample)),
            _ => None,
        })
        .collect();
    assert_eq!(markers, [(id, 0, 6_000)]);
    h.render(6_000);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(4.0));
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn loops_retrigger_every_crossing_even_when_updates_are_delayed() {
    let mut h = Harness::new(32);
    h.clip("tone", 12_000);
    pending(&mut h, "child").set_loaded(target());
    let mut data = source(vec![launch(0.0625, "child")]);
    data.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.0,
        end: 0.25,
    });
    begin(&mut h, data);
    h.render(36_000);
    h.tick();
    let children: Vec<_> = h
        .events
        .instances
        .values()
        .filter(|instance| instance.asset_reference() == "child")
        .collect();
    assert_eq!(children.len(), 3);
    assert_eq!(
        children
            .iter()
            .map(|child| child.start_at.as_ref().unwrap().dsp_sample())
            .collect::<Vec<_>>(),
        [3_000, 15_000, 27_000]
    );
    h.tick();
    assert_eq!(h.events.instances.len(), 4);
}

#[test]
fn loading_preserves_order_and_pending_actions_keep_the_finished_source_alive() {
    let mut h = Harness::new(32);
    h.clip("tone", 12_000);
    let handle = pending(&mut h, "child");
    let id = begin(
        &mut h,
        source(vec![launch(0.0625, "child"), action(0.125, 2.0)]),
    );
    h.render(12_001);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Playing);
    assert_eq!(h.events.global_parameter("cue"), Some(0.0));
    assert!(h.events.instance(id).unwrap().voices.is_empty());
    handle.set_loaded(target());
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(2.0));
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(
        h.events
            .instances
            .values()
            .filter(|instance| instance.asset_reference() == "child")
            .count(),
        1
    );
}

#[test]
fn stopping_cancels_pending_loading_and_later_actions() {
    let mut h = Harness::new(32);
    h.clip("tone", 12_000);
    let handle = pending(&mut h, "child");
    let id = begin(
        &mut h,
        source(vec![launch(0.0, "child"), action(0.125, 2.0)]),
    );
    h.render(6_001);
    h.tick();
    h.events.stop(id, Fade::NONE).unwrap();
    handle.set_loaded(target());
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(0.0));
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn seek_skips_intervening_actions_and_rearms_the_destination() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let id = begin(&mut h, source(vec![action(0.125, 1.0), action(0.5, 2.0)]));
    h.render(1);
    h.events.set_timeline_position(id, 0.5).unwrap();
    h.tick();
    h.render(128);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(2.0));
    h.events.set_timeline_position(id, 0.125).unwrap();
    h.tick();
    h.render(128);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(1.0));
}

#[test]
fn dispatch_budget_defers_work_without_dropping_or_repeating_actions() {
    let mut h = Harness::new(32);
    h.clip("tone", 1);
    let mut ids = Vec::new();
    for value in 1..=5 {
        let data = source(vec![action(0.0, value as f32); 256]);
        let id = h.events.create(Arc::new(data)).unwrap();
        h.events.start(id, Quantization::Immediate).unwrap();
        ids.push(id);
    }
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(4.0));
    assert_eq!(h.events.state(ids[4]), EventState::Playing);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(5.0));
    assert!(
        ids.iter()
            .all(|id| h.events.state(*id) == EventState::Stopped)
    );
}

#[test]
fn invalid_action_lists_are_rejected_and_asset_references_round_trip() {
    for actions in [
        vec![action(f32::NAN, 1.0)],
        vec![action(-1.0, 1.0)],
        vec![action(1.0, 1.0), action(0.0, 1.0)],
        vec![action(0.0, 1.0); 257],
    ] {
        assert!(source(actions).validate().is_err());
    }
    let mut data = source(vec![launch(0.0, "child")]);
    for reference in data.asset_references_mut() {
        *reference = format!("resolved/{reference}");
    }
    let encoded = acacia_binary::to_value(&data).unwrap();
    assert_eq!(AudioEventDefinition::from_value(encoded).unwrap(), data);
    assert!(
        matches!(&data.timeline.actions[0].command, EventCommand::StartEvent { event, .. } if event == "resolved/child")
    );
}

#[test]
fn transitioning_tail_cannot_dispatch_commands_after_the_jump() {
    let mut h = Harness::new(32);
    h.clip("tone", 96_000);
    pending(&mut h, "tail").set_loaded(target());
    let mut data = source(vec![
        action(0.49, 1.0),
        launch(0.501, "tail"),
        action(0.751, 3.0),
    ]);
    data.timeline.markers.push(Marker {
        name: "destination".into(),
        position_seconds: 0.75,
    });
    data.timeline.transitions.push(EventTransition {
        name: "jump".into(),
        instrument: None,
        bridge_seconds: None,
        destination: TransitionDestination::Marker {
            name: "destination".into(),
            offset_seconds: 0.0,
        },
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::NextBeat,
        fade: Fade::linear(0.1),
        late_policy: TransitionLatePolicy::default(),
    });
    let id = begin(&mut h, data);
    h.render(1);
    h.tick();
    h.events.trigger_transition(id, "jump", None).unwrap();
    h.tick();
    h.render(24_100);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(3.0));
    assert_eq!(h.events.instances.len(), 1);
    h.events.set_global_parameter("cue", 4.0).unwrap();
    h.render(4_800);
    h.tick();
    assert_eq!(h.events.global_parameter("cue"), Some(4.0));
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_self_stop_cancels_later_actions_at_the_same_boundary() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let handle = pending(&mut h, "self");
    handle.set_loaded(source(vec![
        TimelineAction {
            position_seconds: 0.125,
            command: EventCommand::StopEvent {
                event: "self".into(),
                fade: Fade::NONE,
            },
        },
        action(0.125, 1.0),
    ]));
    let id = h.events.create(handle.get().unwrap()).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(6_001);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopping);
    assert_eq!(h.events.global_parameter("cue"), Some(0.0));
}

#[test]
fn timeline_reference_cycles_and_marker_overflow_fail_without_unbounded_dispatch() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let handle = pending(&mut h, "self");
    handle.set_loaded(source(vec![launch(0.0, "self")]));
    let id = h.events.create(handle.get().unwrap()).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert!(
        h.events
            .instance(id)
            .unwrap()
            .error()
            .unwrap()
            .contains("cycle")
    );
    assert_eq!(h.events.instances.len(), 1);
    h.tick();
    h.render(1);
    h.tick();

    let mut data = source(vec![action(0.0, 1.0)]);
    data.timeline.loop_region = Some(Region {
        name: "short".into(),
        start: 0.0,
        end: 1.0 / 48_000.0,
    });
    let id = begin(&mut h, data);
    h.render(10_000);
    h.tick();
    assert!(
        h.events
            .instance(id)
            .unwrap()
            .error()
            .unwrap()
            .contains("overflow")
    );
    assert_eq!(h.events.global_parameter("cue"), Some(0.0));
}

#[cfg(feature = "ffi")]
#[test]
fn managed_abi_pause_and_seek_control_action_delivery() {
    use crate::ffi::event::{
        acacia_audio_event_pause, acacia_audio_event_resume,
        acacia_audio_event_set_timeline_position,
    };
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let id = begin(&mut h, source(vec![action(0.125, 1.0), action(0.5, 2.0)]));
    h.render(1);
    h.tick();
    for paused in [true, false] {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(std::mem::replace(
            &mut h.events,
            AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
        ));
        enter_world(&mut world, |_| {
            if paused {
                assert_eq!(acacia_audio_event_pause(id.0), StatusCode::Ok);
                assert_eq!(
                    acacia_audio_event_set_timeline_position(id.0, 0.5),
                    StatusCode::Ok
                );
            } else {
                assert_eq!(acacia_audio_event_resume(id.0), StatusCode::Ok);
            }
        })
        .expect("no world is bound");
        h.events = world.remove_resource::<AudioEvents>().unwrap();
        h.tick();
        h.render(128);
        h.tick();
        assert_eq!(
            h.events.global_parameter("cue"),
            Some(if paused { 0.0 } else { 2.0 })
        );
    }
}
