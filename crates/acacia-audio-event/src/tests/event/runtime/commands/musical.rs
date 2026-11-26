use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::parameter::ParameterFlags;

fn global(h: &mut Harness) {
    let mut data = definition(Instrument::Programmer {
        name: "globals".into(),
    });
    data.parameters.push(parameter(ParameterFlags::GLOBAL));
    h.events.create(Arc::new(data)).unwrap();
}

#[test]
fn musical_control_command_waits_for_its_retimed_boundary_and_executes_once() {
    let mut h = Harness::new(16);
    global(&mut h);
    h.render(1);
    let id = h
        .events
        .create(Arc::new(command(EventCommand::SetGlobalParameter {
            parameter: "gain".into(),
            value: 0.25,
        })))
        .unwrap();
    h.events.start(id, Quantization::NextTick).unwrap();
    h.tick();
    h.beat.set_bpm(60.0).unwrap();
    let at = h.beat.sample_for_beat(1.0 / 480.0);
    h.render((at - 2) as usize);
    h.tick();
    assert_eq!(h.events.global_parameter("gain"), Some(1.0));
    h.render(1);
    h.tick();
    assert_eq!(h.events.global_parameter("gain"), Some(0.25));
    assert_eq!(h.events.state(id), EventState::Stopped);
    h.events.set_global_parameter("gain", 0.5).unwrap();
    h.beat.set_bpm(240.0).unwrap();
    h.render(20);
    h.tick();
    assert_eq!(h.events.global_parameter("gain"), Some(0.5));
}

#[test]
fn stopping_a_quantized_control_before_execution_leaves_its_target_unchanged() {
    let mut h = Harness::new(16);
    global(&mut h);
    h.render(1);
    let id = h
        .events
        .create(Arc::new(command(EventCommand::SetGlobalParameter {
            parameter: "gain".into(),
            value: 0.25,
        })))
        .unwrap();
    h.events.start(id, Quantization::NextTick).unwrap();
    h.tick();
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    h.render(100);
    h.tick();
    assert_eq!(h.events.global_parameter("gain"), Some(1.0));
    let retained: Vec<_> = (0..4096)
        .map(|index| h.beat.schedule_beat(&h.audio, index as f64).unwrap())
        .collect();
    assert_eq!(retained.len(), 4096);
}

#[test]
fn invalid_musical_grids_are_rejected_before_event_admission() {
    let mut h = Harness::new(16);
    let id = h
        .events
        .create(Arc::new(command(EventCommand::SetGlobalParameter {
            parameter: "unused".into(),
            value: 0.25,
        })))
        .unwrap();
    for grid in [
        Quantization::NextBeatMultiple(0),
        Quantization::NextNoteDivision(0),
    ] {
        assert!(h.events.start(id, grid).is_err());
        assert_eq!(h.events.state(id), EventState::Created);
    }
    assert!(h.receiver.is_empty());
}
