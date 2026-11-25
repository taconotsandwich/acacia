use super::{Harness, definition};
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::TimelineAction;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;
use std::sync::Arc;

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

#[test]
fn managed_abi_pause_and_seek_control_action_delivery() {
    use crate::events::event::{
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
