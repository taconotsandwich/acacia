use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::concurrency::AudioConcurrencyRule;
use acacia_audio_mixer::event::concurrency::AudioConcurrencySettings;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::AudioPlacement;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToScript;

#[test]
fn cooldown_history_is_bounded_and_expired_owners_free_capacity() {
    let mut h = Harness::new(8);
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
    for owner in 0..4096 {
        let id = create(&mut h, "owner", &["shared"]);
        h.events
            .set_concurrency_owner(id, acacia_audio_core::engine::owner_from_code(owner))
            .unwrap();
        start(&mut h, id);
        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        h.events.release(id).unwrap();
        h.tick();
    }
    let next = create(&mut h, "next", &["shared"]);
    h.events
        .set_concurrency_owner(next, acacia_audio_core::engine::owner_from_code(4096))
        .unwrap();
    assert!(
        h.events
            .start(next, Quantization::Immediate)
            .unwrap_err()
            .to_string()
            .contains("history is full")
    );
    h.engine.advance_clock(48_000);
    start(&mut h, next);
    assert_eq!(h.events.state(next), EventState::Playing);
}

#[test]
fn nested_children_inherit_owner_before_admission_and_rejection_cleans_up() {
    let mut h = Harness::new(8);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                limit_to_owner: true,
                ..Default::default()
            },
        )
        .unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_audio_event_model::AudioEvent::from(event("child", &["shared"])),
    );
    h.definitions.insert("child".into(), handle);
    let mut parents = Vec::new();
    for owner in [10, 20, 10] {
        let mut definition = event("parent", &[]);
        definition.instrument = Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "child".into(),
            parameters: Default::default(),
        };
        let id = h.events.create(Arc::new(definition)).unwrap();
        h.events
            .set_concurrency_owner(id, acacia_audio_core::engine::owner_from_code(owner))
            .unwrap();
        start(&mut h, id);
        h.tick();
        parents.push(id);
    }
    h.tick();
    for (index, owner) in [10, 20].into_iter().enumerate() {
        let child = h.events.child(parents[index]).unwrap().unwrap();
        assert_eq!(
            h.events.instance(child).unwrap().concurrency_owner(),
            acacia_audio_core::engine::owner_from_code(owner)
        );
        assert_eq!(h.events.state(child), EventState::Playing);
    }
    assert_eq!(h.events.state(parents[2]), EventState::Stopped);
    assert!(h.events.instance(parents[2]).unwrap().error().is_some());
    assert_eq!(h.events.instances.len(), 5);
    h.events.stop(parents[0], AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.tick();
    assert_eq!(h.events.state(parents[0]), EventState::Stopped);
    start(&mut h, parents[2]);
    h.tick();
    assert!(h.events.child(parents[2]).unwrap().is_some());
}

#[test]
fn a_command_in_flight_retains_its_reservation_until_execution_finishes() {
    for rule in [AudioConcurrencyRule::PreventNew, AudioConcurrencyRule::StopOldest] {
        let mut h = Harness::new(8);
        h.audio.configure_concurrency("shared", settings(rule)).unwrap();
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            acacia_audio_event_model::AudioEvent::from(event("launched", &["shared"])),
        );
        h.definitions.insert("launched".into(), handle);
        let mut command = event("command", &["shared"]);
        command.instrument = Instrument::Command {
            command: EventCommand::StartEvent {
                event: "launched".into(),
                parameters: Default::default(),
            },
        };
        let command = h.events.create(Arc::new(command)).unwrap();
        h.events
            .set_concurrency_owner(command, acacia_audio_core::engine::owner_from_code(42))
            .unwrap();
        start(&mut h, command);
        h.tick();
        h.tick();
        assert_eq!(h.events.state(command), EventState::Stopped);
        if rule == AudioConcurrencyRule::PreventNew {
            assert!(h.events.instance(command).unwrap().error().is_some());
            assert_eq!(h.events.instances.len(), 1);
        } else {
            let (_, launched) = h.events.instances.iter().find(|(id, _)| **id != command).unwrap();
            assert_eq!(launched.state(), EventState::Playing);
            assert_eq!(
                launched.concurrency_owner(),
                acacia_audio_core::engine::owner_from_code(42)
            );
            assert!(h.events.instance(command).unwrap().error().is_none());
        }
    }
}

#[test]
fn stopping_a_parent_stolen_by_its_child_does_not_leave_orphaned_reservations() {
    let mut h = Harness::new(8);
    h.audio
        .configure_concurrency("shared", settings(AudioConcurrencyRule::StopOldest))
        .unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_audio_event_model::AudioEvent::from(event("child", &["shared"])),
    );
    h.definitions.insert("child".into(), handle);
    let mut parent = event("parent", &["shared"]);
    parent.instrument = Instrument::Nested {
        inherit_bus: false,
        inherit_parameters: false,
        event: "child".into(),
        parameters: Default::default(),
    };
    let parent = h.events.create(Arc::new(parent)).unwrap();
    start(&mut h, parent);
    for _ in 0..3 {
        h.tick();
    }
    assert_eq!(h.events.state(parent), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
    h.audio.remove_concurrency("shared").unwrap();
}

#[test]
#[cfg(feature = "dimension-3d")]
fn a_nested_child_uses_inherited_position_for_its_initial_admission() {
    let mut h = Harness::new(8);
    h.audio
        .configure_concurrency("shared", settings(AudioConcurrencyRule::StopFarthestThenPreventNew))
        .unwrap();
    let current = create(&mut h, "current", &["shared"]);
    h.events
        .set_placement(current, AudioPlacement::At3D((glam::Vec3::X * 10.0).to_script()))
        .unwrap();
    start(&mut h, current);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_audio_event_model::AudioEvent::from(event("child", &["shared"])),
    );
    h.definitions.insert("child".into(), handle);
    let mut parent = event("parent", &[]);
    parent.instrument = Instrument::Nested {
        inherit_bus: false,
        inherit_parameters: false,
        event: "child".into(),
        parameters: Default::default(),
    };
    let parent = h.events.create(Arc::new(parent)).unwrap();
    h.events
        .set_placement(parent, AudioPlacement::At3D((glam::Vec3::X * 20.0).to_script()))
        .unwrap();
    start(&mut h, parent);
    h.tick();
    h.tick();
    assert_eq!(h.events.state(parent), EventState::Stopped);
    assert_eq!(h.events.state(current), EventState::Playing);
}
