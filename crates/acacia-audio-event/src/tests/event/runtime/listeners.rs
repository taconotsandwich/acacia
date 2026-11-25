use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::event::concurrency::ConcurrencyRule;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::event::concurrency::ConcurrencySettings;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::{
    spatial::listeners::AudioListener, spatial::listeners::ListenerBlend,
    spatial::listeners::ListenerSelection, spatial::listeners::ListenerSet,
};

#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::Placement;

fn selection(mask: u8) -> ListenerSelection {
    ListenerSelection {
        mask,
        blend: ListenerBlend::Nearest,
    }
}

#[test]
fn authored_listener_selection_roundtrips_and_can_be_cleared() {
    let mut data = definition(Instrument::Single {
        clip: "tone".into(),
    });
    data.listeners = Some(ListenerSelection {
        mask: 0x81,
        blend: ListenerBlend::Weighted,
    });
    let encoded = acacia_binary::to_value(&data).unwrap();
    assert_eq!(AudioEventDefinition::from_value(encoded).unwrap(), data);
    assert_eq!(
        toml::from_str::<AudioEventDefinition>(&toml::to_string(&data).unwrap()).unwrap(),
        data
    );
    let mut h = Harness::new(8);
    let id = h.events.create(Arc::new(data.clone())).unwrap();
    assert_eq!(h.events.instance(id).unwrap().listeners(), data.listeners);
    assert_eq!(
        h.events.instance(id).unwrap().effective_listeners(),
        data.listeners.unwrap()
    );
    h.events.set_listeners(id, None).unwrap();
    assert_eq!(
        h.events.instance(id).unwrap().effective_listeners(),
        ListenerSelection::default()
    );
}

#[cfg(feature = "dimension-3d")]
fn two_sides(h: &mut Harness) {
    h.audio.set_default_spatializer(Some("panning")).unwrap();
    h.audio
        .set_listener(
            7,
            Some(AudioListener {
                state: ListenerState {
                    position: glam::Vec3::X * 8.0,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    h.render(1);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn event_assignment_changes_the_rendered_side_and_zero_mask_keeps_time_moving() {
    let mut h = Harness::new(16);
    two_sides(&mut h);
    h.clip("tone", 48_000);
    let mut data = definition(Instrument::Single {
        clip: "tone".into(),
    });
    data.listeners = Some(selection(0x80));
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events
        .set_placement(id, Placement::At3D(glam::Vec3::X * 4.0))
        .unwrap();
    h.events.update_spatial(0.01, |_| Some(glam::Vec3::X * 4.0));
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let right = h.render(4);
    assert!(
        right
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| frame[0].abs() < 1e-6 && frame[1] > 0.0)
    );
    h.events.set_listeners(id, Some(selection(1))).unwrap();
    assert_eq!(h.events.instance(id).unwrap().builtins[1], -90.0);
    h.tick();
    let left = h.render(4);
    assert!(
        left.as_chunks::<2>()
            .0
            .iter()
            .all(|frame| frame[0] > 0.0 && frame[1].abs() < 1e-6)
    );
    let voice = h.events.instance(id).unwrap().voices[0].id;
    let before = h.audio.voice_monitor(voice).unwrap().position_seconds();
    h.events.set_listeners(id, Some(selection(0))).unwrap();
    h.tick();
    assert_eq!(h.render(4), vec![0.0; 8]);
    assert!(h.audio.voice_monitor(voice).unwrap().position_seconds() > before);
}

#[test]
fn scheduled_layers_retry_listener_changes_without_losing_partial_progress() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let data = definition(Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "tone".into(),
                volume: 1.0,
                playback_rate: 1.0,
                ..Default::default()
            };
            2
        ],
    });
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    h.render(1);
    let ids: Vec<_> = h
        .events
        .instance(id)
        .unwrap()
        .voices
        .iter()
        .map(|voice| voice.id)
        .collect();
    assert_eq!(ids.len(), 2);
    h.audio.set_master_volume(1.0).unwrap();
    h.events.set_listeners(id, Some(selection(0x80))).unwrap();
    h.tick();
    assert!(
        ids.iter()
            .all(|id| h.audio.voice_listeners(*id).unwrap() == ListenerSelection::default())
    );
    h.render(1);
    h.tick();
    assert_eq!(h.audio.voice_listeners(ids[0]).unwrap(), selection(0x80));
    assert_eq!(
        h.audio.voice_listeners(ids[1]).unwrap(),
        ListenerSelection::default()
    );
    h.render(1);
    h.tick();
    assert!(
        ids.iter()
            .all(|id| h.audio.voice_listeners(*id).unwrap() == selection(0x80))
    );
    h.render(24_001);
    assert!(ids.iter().all(|id| {
        h.engine
            .active_voices
            .get(id)
            .is_some_and(|voice| voice.listeners == selection(0x80))
    }));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_child_keeps_its_selection_until_an_explicit_parent_override() {
    let mut h = Harness::new(32);
    two_sides(&mut h);
    h.clip("tone", 48_000);
    let mut leaf = definition(Instrument::Single {
        clip: "tone".into(),
    });
    leaf.name = "leaf".into();
    leaf.listeners = Some(selection(0x80));
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(leaf);
    h.definitions.insert("leaf".into(), handle);
    let root = h
        .events
        .create(Arc::new(definition(Instrument::Nested {
            event: "leaf".into(),
            parameters: Default::default(),
            inherit_bus: false,
            inherit_parameters: false,
        })))
        .unwrap();
    h.events
        .set_placement(root, Placement::At3D(glam::Vec3::X * 4.0))
        .unwrap();
    h.events.update_spatial(0.01, |_| Some(glam::Vec3::X * 4.0));
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    let right = h.render(1);
    assert!(right[0].abs() < 1e-6 && right[1] > 0.0);
    assert_eq!(h.events.instance(child).unwrap().builtins[1], 90.0);
    h.events.set_listeners(root, Some(selection(1))).unwrap();
    h.tick();
    assert_eq!(
        h.events.instance(child).unwrap().listeners(),
        Some(selection(0x80))
    );
    assert_eq!(
        h.events.instance(child).unwrap().effective_listeners(),
        selection(1)
    );
    assert_eq!(h.events.instance(child).unwrap().builtins[1], -90.0);
    let left = h.render(1);
    assert!(left[0] > 0.0 && left[1].abs() < 1e-6);
    h.events.set_listeners(child, Some(selection(0))).unwrap();
    h.tick();
    assert_eq!(
        h.events.instance(child).unwrap().effective_listeners(),
        selection(1)
    );
    h.render(1);
    h.events.set_listeners(root, None).unwrap();
    h.tick();
    assert_eq!(
        h.events.instance(child).unwrap().effective_listeners(),
        selection(0)
    );
    assert_eq!(h.render(1), [0.0, 0.0]);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn event_distance_admission_uses_its_effective_listener_mask() {
    let mut h = Harness::new(16);
    h.audio
        .configure_concurrency(
            "space",
            ConcurrencySettings {
                rule: ConcurrencyRule::StopFarthestThenPreventNew,
                ..Default::default()
            },
        )
        .unwrap();
    h.audio
        .set_listener(
            7,
            Some(AudioListener {
                state: ListenerState {
                    position: glam::Vec3::X * 100.0,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    let mut data = definition(Instrument::Programmer {
        name: "pending".into(),
    });
    data.concurrency = vec!["space".into()];
    let a = h.events.create(Arc::new(data.clone())).unwrap();
    let b = h.events.create(Arc::new(data)).unwrap();
    h.events
        .set_placement(a, Placement::At3D(glam::Vec3::X * 99.0))
        .unwrap();
    h.events
        .set_placement(b, Placement::At3D(glam::Vec3::X * 3.0))
        .unwrap();
    h.events.set_listeners(a, Some(selection(0x80))).unwrap();
    h.events.start(a, Quantization::Immediate).unwrap();
    assert!(h.events.start(b, Quantization::Immediate).is_err());
    h.events.set_listeners(a, Some(selection(1))).unwrap();
    h.events.start(b, Quantization::Immediate).unwrap();
    assert_eq!(h.events.state(a), EventState::Stopping);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn event_builtins_follow_the_nearest_active_listener_and_removal() {
    let mut h = Harness::new(32);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single {
            clip: "tone".into(),
        })))
        .unwrap();
    h.events
        .set_placement(id, Placement::At3D(glam::Vec3::X * 99.0))
        .unwrap();
    let listener = AudioListener {
        state: ListenerState {
            position: glam::Vec3::X * 100.0,
            ..Default::default()
        },
        ..Default::default()
    };
    h.audio.set_listener(7, Some(listener)).unwrap();
    h.events
        .update_spatial(0.01, |_| Some(glam::Vec3::X * 99.0));
    assert_eq!(
        h.events.instance(id).unwrap().builtins,
        [1.0, 90.0, 0.0, 0.0]
    );
    h.audio
        .set_listener(
            7,
            Some(AudioListener {
                weight: 0.0,
                ..listener
            }),
        )
        .unwrap();
    h.events
        .update_spatial(0.01, |_| Some(glam::Vec3::X * 99.0));
    assert_eq!(
        h.events.instance(id).unwrap().builtins,
        [99.0, -90.0, 0.0, 0.0]
    );
    h.audio.set_listener(0, None).unwrap();
    h.events
        .update_spatial(0.01, |_| Some(glam::Vec3::X * 99.0));
    assert_eq!(
        h.events.instance(id).unwrap().builtins,
        [f32::MAX, 0.0, 0.0, 0.0]
    );
}

#[test]
fn directional_builtins_use_the_dominant_weighted_listener_without_overflow() {
    let mut listeners = ListenerSet::default();
    listeners
        .set(
            1,
            Some(AudioListener {
                state: ListenerState {
                    position: glam::Vec3::X * 10.0,
                    ..Default::default()
                },
                weight: 3.0,
                ..Default::default()
            }),
        )
        .unwrap();
    let selection = ListenerSelection {
        mask: 3,
        blend: ListenerBlend::Weighted,
    };
    let builtins = crate::event::automation_runtime::spatial_builtins(
        &listeners,
        selection,
        glam::Vec3::X * 9.0,
        2.0,
    );
    assert_eq!(builtins, [3.0, 90.0, 0.0, 2.0]);
    listeners
        .set(
            0,
            Some(AudioListener {
                state: ListenerState {
                    position: glam::Vec3::X * -f32::MAX,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    listeners.set(1, None).unwrap();
    let builtins = crate::event::automation_runtime::spatial_builtins(
        &listeners,
        selection,
        glam::Vec3::X * f32::MAX,
        0.0,
    );
    assert_eq!(builtins, [f32::MAX, -90.0, 0.0, 0.0]);
}
