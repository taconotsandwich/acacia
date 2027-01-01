use super::*;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::notices::{AudioProgrammerRequest, PendingNotice};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::StealingMode;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::concurrency::AudioConcurrencyRule;
use acacia_audio_mixer::event::concurrency::AudioConcurrencySettings;
use acacia_audio_mixer::event::ducking::AudioConcurrencyDucking;

fn controller(h: &Harness) -> AudioEvents {
    AudioEvents::new(&h.audio, 16, 123).unwrap()
}

fn tick(h: &mut Harness, events: &mut AudioEvents) {
    events.update(
        &mut h.audio,
        &mut h.mixer,
        &mut h.beat,
        |path| Ok(h.clips[path].clone()),
        |path| Ok(h.definitions[path].clone()),
        |path| Ok(h.snapshots[path].clone()),
    );
}

#[test]
fn controllers_share_group_limits_and_stopping_one_preserves_the_other() {
    let mut h = Harness::new(16);
    h.audio
        .configure_concurrency("shared", AudioConcurrencySettings::default())
        .unwrap();
    let mut other = controller(&h);
    let first = create(&mut h, "first", &["shared"]);
    let second = other.create(Arc::new(event("second", &["shared"]))).unwrap();
    start(&mut h, first);
    assert!(other.start(second, Quantization::Immediate).is_err());
    h.events.stop_all(AudioFade::IMMEDIATE).unwrap();
    other.start(second, Quantization::Immediate).unwrap();
    h.events.stop_all(AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert!(h.events.start(first, Quantization::Immediate).is_err());
    assert!(h.audio.remove_concurrency("shared").is_err());
    drop(other);
    start(&mut h, first);
}

#[test]
fn cross_controller_steals_cancel_a_command_before_it_can_execute() {
    let mut h = Harness::new(16);
    h.audio
        .configure_concurrency("shared", settings(AudioConcurrencyRule::StopOldest))
        .unwrap();
    let mut other = controller(&h);
    let mut definition = event("command", &["shared"]);
    definition.instrument = Instrument::Command {
        command: EventCommand::StartEvent {
            event: "must-not-resolve".into(),
            parameters: Default::default(),
        },
    };
    let command = other.create(Arc::new(definition)).unwrap();
    other.start(command, Quantization::Immediate).unwrap();
    let incoming = create(&mut h, "new", &["shared"]);
    start(&mut h, incoming);
    tick(&mut h, &mut other);
    assert_eq!(other.state(command), EventState::Stopped);
    assert!(other.instance(command).unwrap().error().is_none());
    assert_eq!(h.events.state(incoming), EventState::Playing);
}

#[test]
fn definition_instance_limits_also_span_controllers() {
    let mut h = Harness::new(16);
    let mut other = controller(&h);
    let mut definition = event("limited", &[]);
    definition.max_instances = 1;
    definition.stealing = StealingMode::None;
    let definition = Arc::new(definition);
    let a = h.events.create(definition.clone()).unwrap();
    let b = other.create(definition).unwrap();
    start(&mut h, a);
    assert!(
        other
            .start(b, Quantization::Immediate)
            .unwrap_err()
            .to_string()
            .contains("instance limit")
    );
    h.events.stop(a, AudioFade::IMMEDIATE).unwrap();
    other.start(b, Quantization::Immediate).unwrap();
}

#[test]
fn owner_cooldown_survives_controller_replacement_and_other_owners() {
    let mut h = Harness::new(16);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                limit_to_owner: true,
                retrigger_seconds: 1.0,
                ..Default::default()
            },
        )
        .unwrap();
    let first = create(&mut h, "first", &["shared"]);
    h.events
        .set_concurrency_owner(first, acacia_audio_core::engine::owner_from_code(7))
        .unwrap();
    start(&mut h, first);
    h.events = controller(&h);
    let same = create(&mut h, "same", &["shared"]);
    h.events
        .set_concurrency_owner(same, acacia_audio_core::engine::owner_from_code(7))
        .unwrap();
    assert!(h.events.start(same, Quantization::Immediate).is_err());
    let different = create(&mut h, "different", &["shared"]);
    h.events
        .set_concurrency_owner(different, acacia_audio_core::engine::owner_from_code(8))
        .unwrap();
    start(&mut h, different);
    h.engine.advance_clock(47_999);
    assert!(h.events.start(same, Quantization::Immediate).is_err());
    h.engine.advance_clock(1);
    start(&mut h, same);
}

#[test]
fn interleaved_ids_do_not_skip_new_nested_events_during_update() {
    let mut h = Harness::new(16);
    let mut other = controller(&h);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(event("leaf", &[])));
    h.definitions.insert("leaf".into(), handle);
    let mut definition = event("root", &[]);
    definition.instrument = Instrument::Nested {
        event: "leaf".into(),
        inherit_bus: false,
        inherit_parameters: false,
        parameters: Default::default(),
    };
    let root = h.events.create(Arc::new(definition)).unwrap();
    let foreign = other.create(Arc::new(event("foreign", &[]))).unwrap();
    start(&mut h, root);
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert!(root.raw() < foreign.raw() && foreign.raw() < child.raw());
    assert!(h.events.drain_notices().any(|notice| matches!(notice,
        PendingNotice::ProgrammerRequest(AudioProgrammerRequest { event, .. }) if event == child)));
    assert_eq!(other.state(foreign), EventState::Created);
}

#[test]
fn quietest_stealing_reads_live_controls_from_another_controller() {
    let mut h = Harness::new(16);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                max_count: 2,
                ..settings(AudioConcurrencyRule::StopQuietest)
            },
        )
        .unwrap();
    let mut other = controller(&h);
    let a = create(&mut h, "a", &["shared"]);
    let b = other.create(Arc::new(event("b", &["shared"]))).unwrap();
    start(&mut h, a);
    other.start(b, Quantization::Immediate).unwrap();
    other.set_volume(b, 0.01).unwrap();
    let c = create(&mut h, "c", &["shared"]);
    start(&mut h, c);
    tick(&mut h, &mut other);
    assert_eq!(other.state(b), EventState::Stopped);
    assert_eq!(h.events.state(a), EventState::Playing);
}

#[test]
fn ducking_ranks_members_across_controllers_and_recovers() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                max_count: 2,
                ducking: AudioConcurrencyDucking {
                    volume_scale: 0.25,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    let mut other = controller(&h);
    let mut first = event("first", &["shared"]);
    first.instrument = Instrument::Single { clip: "tone".into() };
    let a = h.events.create(Arc::new(first)).unwrap();
    start(&mut h, a);
    h.tick();
    h.render(1);
    let b = other.create(Arc::new(event("second", &["shared"]))).unwrap();
    other.start(b, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    let voice = h.events.instance(a).unwrap().voices[0].id;
    assert_eq!(h.engine.active_voices.get(&voice).unwrap().ducking_fade.current, 0.25);
    other.stop(b, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(1);
    assert_eq!(h.engine.active_voices.get(&voice).unwrap().ducking_fade.current, 1.0);
}

#[test]
fn runtime_replacement_preserves_remaining_cooldown_at_the_new_clock_rate() {
    let mut h = Harness::new(8);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                retrigger_seconds: 1.0,
                ..Default::default()
            },
        )
        .unwrap();
    h.engine.advance_clock(96_000);
    let a = create(&mut h, "a", &["shared"]);
    start(&mut h, a);
    h.events.stop(a, AudioFade::IMMEDIATE).unwrap();
    h.engine.advance_clock(36_000);
    let config = AudioMixerSettings {
        sample_rate: 96_000,
        ..Default::default()
    };
    let clock = Arc::new(DspClock::new(config.sample_rate));
    let (sender, _receiver) = acacia_audio_clock::transport::runtime_channel(16);
    let (_, reclaim) =
        acacia_audio_mixer::mixer::reclaim::reclaim_channel(16, &acacia_audio_core::AudioMemory::default()).unwrap();
    let control = acacia_audio_io::runtime_control::AudioRuntimeControl::new(h.audio.memory());
    let generation = control.begin_generation();
    h.audio.replace_runtime(
        sender,
        clock.clone(),
        Default::default(),
        reclaim,
        control,
        generation,
        true,
        &config,
    );
    let b = create(&mut h, "b", &["shared"]);
    clock.advance(23_999);
    assert!(h.events.start(b, Quantization::Immediate).is_err());
    clock.advance(1);
    start(&mut h, b);
}
