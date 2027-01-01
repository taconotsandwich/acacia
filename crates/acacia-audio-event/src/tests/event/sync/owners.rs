use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::AudioOwnerId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;

use super::*;
use crate::live_update::AudioLiveEdit;
use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;

fn two_owners(h: &mut Harness) -> (AudioOwnerId, AudioOwnerId) {
    (
        h.events.register_audio_owner().unwrap(),
        h.events.register_audio_owner().unwrap(),
    )
}

#[test]
fn two_owners_of_one_event_render_different_pcm() {
    let mut h = Harness::new();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    let (quiet, loud) = two_owners(&mut h);
    let quiet_id = h.start(&definition, quiet);
    let loud_id = h.start(&definition, loud);
    h.events.set_owner_parameter(quiet, "gain", 0.25).unwrap();
    h.events.set_owner_parameter(loud, "gain", 0.75).unwrap();
    assert_eq!(h.events.parameter(quiet_id, "gain"), Some(0.25));
    assert_eq!(h.events.parameter(loud_id, "gain"), Some(0.75));

    h.tick();
    let both = h.render(8)[0];
    h.events.set_owner_parameter(loud, "gain", 0.0).unwrap();
    h.tick();
    let quiet_alone = h.render(8)[0];
    h.events.set_owner_parameter(loud, "gain", 0.75).unwrap();
    h.events.set_owner_parameter(quiet, "gain", 0.0).unwrap();
    h.tick();
    let loud_alone = h.render(8)[0];

    assert!(quiet_alone > 0.0);
    assert!(close(loud_alone / quiet_alone, 3.0));
    assert!(close(both, quiet_alone + loud_alone));
}

#[test]
fn a_released_owner_falls_back_to_the_global_value() {
    let mut h = Harness::new();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    let owner = h.events.register_audio_owner().unwrap();
    let id = h.start(&definition, owner);
    h.events.set_global_parameter("gain", 0.5).unwrap();
    h.events.set_owner_parameter(owner, "gain", 0.25).unwrap();
    h.tick();
    let owned = h.render(8)[0];

    h.events.release_audio_owner(owner).unwrap();
    assert!(!h.events.audio_owner_live(owner));
    assert_eq!(h.events.parameter(id, "gain"), Some(0.5));
    assert_eq!(h.events.owner_parameter(owner, "gain"), Some(0.5));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Playing);
    let fallback = h.render(8)[0];
    assert!(close(fallback / owned, 2.0));
}

#[test]
fn clearing_an_owner_value_follows_the_global_again() {
    let mut h = Harness::new();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    let owner = h.events.register_audio_owner().unwrap();
    let id = h.start(&definition, owner);
    h.events.set_owner_parameter(owner, "gain", 0.25).unwrap();
    h.events.set_global_parameter("gain", 0.5).unwrap();
    assert_eq!(h.events.parameter(id, "gain"), Some(0.25));
    h.events.clear_owner_parameter(owner, "gain").unwrap();
    assert_eq!(h.events.parameter(id, "gain"), Some(0.5));
}

#[test]
fn budget_exhaustion_errors_until_an_owner_is_released() {
    let mut h = Harness::new();
    assert_eq!(h.events.audio_owner_budget(), DEFAULT_AUDIO_OWNER_BUDGET);
    h.events.set_audio_owner_budget(2).unwrap();
    let (first, second) = two_owners(&mut h);
    assert!(matches!(
        h.events.register_audio_owner(),
        Err(AudioError::InvalidParameter {
            reason: "audio owner budget exhausted",
            ..
        })
    ));
    assert!(h.events.set_audio_owner_budget(1).is_err());
    h.events.release_audio_owner(first).unwrap();
    let third = h.events.register_audio_owner().unwrap();
    assert_eq!(h.events.audio_owners().collect::<Vec<_>>(), [second, third]);
}

#[test]
fn stale_ids_never_resolve_again() {
    let mut h = Harness::new();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    let stale = h.events.register_audio_owner().unwrap();
    assert_ne!(stale.raw(), 0);
    h.events.release_audio_owner(stale).unwrap();
    let fresh = h.events.register_audio_owner().unwrap();
    assert_ne!(stale, fresh);
    assert!(h.events.release_audio_owner(stale).is_err());
    h.events.create(Arc::clone(&definition)).unwrap();
    assert!(h.events.set_owner_parameter(stale, "gain", 0.5).is_err());
    assert!(h.events.clear_owner_parameter(stale, "gain").is_err());
    let id = h.events.create(definition).unwrap();
    assert!(h.events.set_audio_owner(id, stale).is_err());
}

#[test]
fn only_an_unowned_instance_writes_the_shared_fallback() {
    let mut h = Harness::new();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    let owner = h.events.register_audio_owner().unwrap();
    let owned = h.events.create(Arc::clone(&definition)).unwrap();
    h.events.set_audio_owner(owned, owner).unwrap();
    let unowned = h.events.create(definition).unwrap();

    h.events.set_parameter(owned, "gain", 0.25).unwrap();
    assert_eq!(h.events.global_parameter("gain"), Some(1.0));
    assert_eq!(h.events.parameter(unowned, "gain"), Some(1.0));
    h.events.set_parameter(unowned, "gain", 0.5).unwrap();
    assert_eq!(h.events.global_parameter("gain"), Some(0.5));
    assert_eq!(h.events.parameter(owned, "gain"), Some(0.25));

    h.events.release_audio_owner(owner).unwrap();
    assert!(h.events.set_parameter(owned, "gain", 0.1).is_err());
    assert_eq!(h.events.global_parameter("gain"), Some(0.5));
}

#[test]
fn owner_and_global_scopes_of_one_name_conflict() {
    let mut h = Harness::new();
    h.events.create(gain_event(AudioEventParameterFlags::OWNER)).unwrap();
    assert!(h.events.create(gain_event(AudioEventParameterFlags::GLOBAL)).is_err());
}

#[test]
fn owner_ramps_follow_the_clock_and_not_the_block_size() {
    let finish = |blocks: &[usize]| {
        let mut h = Harness::new();
        let definition = gain_event(AudioEventParameterFlags::OWNER | AudioEventParameterFlags::VELOCITY);
        let owner = h.events.register_audio_owner().unwrap();
        h.start(&definition, owner);
        h.events.set_owner_parameter_velocity(owner, "gain", 2.0).unwrap();
        h.events.set_owner_parameter(owner, "gain", 0.0).unwrap();
        h.tick();
        for frames in blocks {
            h.render(*frames);
            h.tick();
        }
        h.events.owner_parameter(owner, "gain").unwrap()
    };
    let whole = finish(&[9_600]);
    let split = finish(&[64; 150]);
    assert!(close(whole, 0.6), "{whole}");
    assert!(close(whole, split), "{whole} {split}");
}

#[test]
fn replay_matches_the_owner_scoped_render() {
    let mut h = Harness::new();
    let capture = h.audio.capture_commands(Default::default()).unwrap();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    let (quiet, loud) = two_owners(&mut h);
    h.start(&definition, quiet);
    h.start(&definition, loud);
    h.events.set_owner_parameter(quiet, "gain", 0.25).unwrap();
    h.events.set_owner_parameter(loud, "gain", 0.75).unwrap();
    h.tick();
    let mut expected = h.render(256);
    h.events.release_audio_owner(loud).unwrap();
    h.tick();
    expected.extend(h.render(256));
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
    drop(h);

    let mut replay = AudioCommandReplay::new(log, &AudioMemory::default()).unwrap();
    let mut samples = Vec::new();
    while !replay.is_finished() {
        let mut block = vec![0.0; 37 * usize::from(replay.channels())];
        let frames = replay.render(&mut block).unwrap();
        samples.extend_from_slice(&block[..frames * usize::from(replay.channels())]);
    }
    assert_eq!(samples, expected);
}

#[test]
fn inspection_lists_owner_values_and_live_edits_reach_them() {
    let mut h = Harness::new();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    let id = h.events.create(definition).unwrap();
    assert!(
        AudioInspection::capture(&h.audio, &h.mixer, Some(&h.events), None)
            .sync
            .is_none()
    );
    let owner = h.events.register_audio_owner().unwrap();
    h.events.set_audio_owner(id, owner).unwrap();
    let edit: AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "sync",
        "edit": { "operation": "owner_parameter", "owner": owner.raw(), "name": "gain", "value": 0.5 },
    }))
    .unwrap();
    let mut context = crate::AudioLiveContext {
        audio: &mut h.audio,
        mixer: &mut h.mixer,
        events: Some(&mut h.events),
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    edit.apply(&mut context).unwrap();

    let inspected = AudioInspection::capture(&h.audio, &h.mixer, Some(&h.events), None);
    let sync = inspected.sync.as_ref().unwrap();
    assert_eq!(sync.owner_budget, DEFAULT_AUDIO_OWNER_BUDGET);
    assert_eq!(sync.owners[0].id, owner);
    assert_eq!(sync.owners[0].parameters[0].name, "gain");
    assert_eq!(sync.owners[0].parameters[0].value, 0.5);
    let event = inspected
        .events
        .as_ref()
        .unwrap()
        .instances
        .iter()
        .find(|event| event.id == id)
        .unwrap();
    assert_eq!(event.parameters[0].value, 0.5);
}

/// Inheritance copies a parent's local value into a child. Owner values already
/// have a single source, so a child's owner parameter must not take a copy.
#[test]
fn nested_inheritance_leaves_a_child_owner_parameter_alone() {
    let mut h = Harness::new();
    let owner = h.events.register_audio_owner().unwrap();
    let mut child = (*gain_event(AudioEventParameterFlags::OWNER)).clone();
    child.name = "leaf".into();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(child));
    h.definitions.insert("leaf".into(), handle);

    let mut parent = event(Instrument::Nested {
        inherit_bus: false,
        inherit_parameters: true,
        event: "leaf".into(),
        parameters: Default::default(),
    });
    parent.parameters = vec![continuous("gain", AudioEventParameterFlags::empty(), 0.25)];
    let root = h.start(&Arc::new(parent), owner);
    h.tick();
    // The child takes the parent's owner, and loading it declares the owner row.
    let child = h.events.child(root).unwrap().unwrap();
    h.events.set_owner_parameter(owner, "gain", 0.75).unwrap();
    h.tick();
    assert_eq!(h.events.parameter(child, "gain"), Some(0.75));
    assert_eq!(h.events.parameter(root, "gain"), Some(0.25));
}

/// The plugin schedules the game sync tick in `Phase::EarlyUpdate`. A value that
/// tick advances must reach `audio_event_update` in the same frame.
#[test]
fn a_frame_applies_the_owner_value_its_own_sync_tick_advanced() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 256,
        ..AudioMixerSettings::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    let events = AudioEvents::new(AudioState::of(&app.world.resource::<Audio>()), 8, 7).unwrap();
    app.add_resource(events);

    let mut definition = event(Instrument::Programmer { name: "tone".into() });
    definition.parameters = vec![continuous(
        "gain",
        AudioEventParameterFlags::OWNER | AudioEventParameterFlags::VELOCITY,
        1.0,
    )];
    definition.automation =
        vec![Automation::new("gain", AutomationTarget::Volume, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()];
    {
        let mut events = app.world.resource_mut::<AudioEvents>();
        let owner = events.register_audio_owner().unwrap();
        let id = events.create(Arc::new(definition)).unwrap();
        events.set_audio_owner(id, owner).unwrap();
        events.set_programmer_clip(id, &constant_audio(480_000)).unwrap();
        events.start(id, Quantization::Immediate).unwrap();
        events.set_owner_parameter_velocity(owner, "gain", 1.0).unwrap();
        events.set_owner_parameter(owner, "gain", 0.0).unwrap();
    }
    app.update();
    let first = AudioState::of(&app.world.resource::<Audio>()).render(4_800).unwrap()[0];
    assert!(first > 0.0);
    app.update();
    let second = AudioState::of(&app.world.resource::<Audio>()).render(1).unwrap()[0];
    // A tenth of a second at one unit per second. Without the tick running first
    // this frame would still apply the value from the previous frame.
    assert!(close(second / first, 0.9), "{}", second / first);
}
