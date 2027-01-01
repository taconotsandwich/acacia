use super::*;
use acacia_audio_bank::AudioBank;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::Quantization;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioBankAsset;
use acacia_audio_event_model::AudioEvent;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::StealingMode;
use acacia_audio_event_model::TimelineAction;

#[test]
fn imported_nested_event_ids_pin_the_transitive_banks_before_the_first_update() {
    let mut h = Harness::new(32);
    let banks = h.audio.banks().clone();
    let clips = banks.create("clips").unwrap();
    let definitions = banks.create("definitions").unwrap();
    let source = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&source);
    acacia_loader::engine::handle_set_loaded(
        &source,
        AudioClip::buffered(vec![0.5; 480].into(), 48_000, 1, 480, 0.01),
    );
    let child = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&child);
    acacia_loader::engine::handle_set_loaded(
        &child,
        acacia_audio_event_model::AudioEvent::from(definition(Instrument::Single {
            clip: source.id().to_string(),
        })),
    );
    banks
        .insert(clips, "tone", AudioBankAsset::try_from(&source).unwrap())
        .unwrap();
    banks
        .insert(definitions, "child", AudioBankAsset::try_from(&child).unwrap())
        .unwrap();
    let exported = banks.asset::<AudioEvent>(definitions, "child").unwrap();
    assert!(Arc::ptr_eq(&exported.get().unwrap(), &child.get().unwrap()));
    drop(exported);
    let parent = h
        .events
        .create(Arc::new(definition(Instrument::Nested {
            event: child.id().to_string(),
            parameters: Default::default(),
            inherit_parameters: false,
            inherit_bus: false,
        })))
        .unwrap();
    acacia_loader::engine::handle_set_missing(&source);
    acacia_loader::engine::handle_set_missing(&child);
    h.events.start(parent, Quantization::Immediate).unwrap();
    for bank in [clips, definitions] {
        assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
        banks.unload(bank).unwrap();
    }
    h.tick();
    assert!(h.render(64).iter().any(|sample| *sample > 0.0));
    h.render(1024);
    h.tick();
    assert_eq!(h.events.state(parent), EventState::Stopped);
    for bank in [clips, definitions] {
        assert!(banks.info(bank).is_err());
    }
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

#[test]
fn shared_asset_uses_a_live_bank_when_another_owner_is_unloading() {
    let mut h = Harness::new(32);
    let banks = h.audio.banks().clone();
    let first = banks.create("first").unwrap();
    let second = banks.create("second").unwrap();
    let identity = AssetId::new();
    let asset = AudioBankAsset::Clip(
        identity,
        Arc::new(AudioClip::buffered(vec![0.5; 480].into(), 48_000, 1, 480, 0.01)),
    );
    banks.insert(first, "tone", asset.clone()).unwrap();
    banks.insert(second, "tone", asset).unwrap();
    let hold = banks.retain(first).unwrap();
    banks.unload(first).unwrap();
    let event = h
        .events
        .create(Arc::new(definition(Instrument::Single {
            clip: identity.to_string(),
        })))
        .unwrap();
    h.events.start(event, Quantization::Immediate).unwrap();
    assert_eq!(banks.info(first).unwrap().residency_leases, 1);
    assert_eq!(banks.info(second).unwrap().residency_leases, 1);
    drop(hold);
    banks.unload(second).unwrap();
    h.tick();
    assert!(h.render(64).iter().any(|sample| *sample > 0.0));
    h.render(1024);
    h.tick();
    assert!(banks.list().is_empty());
}

#[test]
fn bank_clip_references_play_through_the_event_resolver_and_unload_keeps_running_voices() {
    let mut h = Harness::new(32);
    let banks = h.audio.banks().clone();
    let bank = banks.create("music").unwrap();
    let source = AudioClip::buffered(vec![0.5; 480].into(), 48_000, 1, 480, 0.01);
    banks
        .insert(
            bank,
            "tone",
            acacia_audio_device::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(source.clone())),
        )
        .unwrap();
    drop(source);
    let reference = banks.asset_reference(bank, "tone").unwrap();
    let definition = Arc::new(definition(Instrument::Single { clip: reference }));
    let id = h.events.create(definition.clone()).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    banks.unload(bank).unwrap();
    assert!(banks.info(bank).unwrap().unloading);
    assert!(h.render(64).iter().any(|sample| *sample > 0.0));
    assert_eq!(banks.memory().samples().pcm_bytes, 1920);
    let missing = h.events.create(definition).unwrap();
    assert!(h.events.start(missing, Quantization::Immediate).is_err());
    assert_eq!(h.events.state(missing), EventState::Created);
    h.render(1024);
    h.tick();
    assert!(banks.info(bank).is_err());
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

fn bank_clip(h: &Harness, name: &str, frames: usize) -> (AudioBank, String) {
    let banks = h.audio.banks();
    let bank = banks.create(name).unwrap();
    let clip = AudioClip::buffered(
        vec![0.5; frames].into(),
        48_000,
        1,
        frames as u64,
        frames as f64 / 48_000.0,
    );
    banks
        .insert(
            bank,
            "tone",
            acacia_audio_device::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(clip.clone())),
        )
        .unwrap();
    (bank, banks.asset_reference(bank, "tone").unwrap())
}

#[test]
fn scheduled_start_retains_one_lease_per_bank_before_any_voice_exists() {
    let mut h = Harness::new(32);
    let (bank, reference) = bank_clip(&h, "scheduled", 480);
    let banks = h.audio.banks().clone();
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Layered {
            layers: vec![
                EventLayer {
                    clip: reference.clone(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                },
                EventLayer {
                    clip: reference,
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                },
            ],
        })))
        .unwrap();
    h.engine.advance_clock(100);
    h.events.start(id, Quantization::NextBeat).unwrap();
    assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    banks.unload(bank).unwrap();
    h.tick();
    assert!(h.render(23_900).iter().all(|sample| *sample == 0.0));
    assert!(banks.info(bank).unwrap().unloading);
    assert!(h.render(481).iter().any(|sample| *sample > 0.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(banks.info(bank).is_err());
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

#[test]
fn scatterer_can_resolve_later_emissions_after_unload_is_requested() {
    let mut h = Harness::new(1);
    let (bank, reference) = bank_clip(&h, "scatter", 4);
    let banks = h.audio.banks().clone();
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Scatterer {
            clips: vec![reference],
            interval_seconds: (0.01, 0.01),
            spread: 0.0,
            count: 3,
        })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.events.instance(id).unwrap().spawned, 1);
    banks.unload(bank).unwrap();
    assert!(h.render(480).iter().any(|sample| *sample > 0.0));
    h.tick();
    assert_eq!(h.events.instance(id).unwrap().spawned, 2);
    assert!(h.render(480).iter().any(|sample| *sample > 0.0));
    h.tick();
    assert_eq!(h.events.instance(id).unwrap().spawned, 3);
    assert!(h.render(480).iter().any(|sample| *sample > 0.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(h.events.instance(id).unwrap().error().is_none());
    assert!(banks.info(bank).is_err());
}

#[test]
fn failed_start_rolls_back_leases_without_stealing_or_changing_state() {
    let mut h = Harness::new(32);
    let (bank, reference) = bank_clip(&h, "admission", 480);
    let banks = h.audio.banks().clone();
    let mut data = definition(Instrument::Single {
        clip: reference.clone(),
    });
    data.max_instances = 1;
    data.stealing = StealingMode::None;
    let definition = Arc::new(data.clone());
    let first = h.events.create(definition.clone()).unwrap();
    let rejected = h.events.create(definition).unwrap();
    h.events.start(first, Quantization::Immediate).unwrap();
    assert!(h.events.start(rejected, Quantization::Immediate).is_err());
    assert_eq!(h.events.state(rejected), EventState::Created);
    assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
    data.stealing = StealingMode::Oldest;
    data.instrument = Instrument::Multi {
        clips: vec![reference, "bank:0/missing".into()],
        selection: SelectionMode::Sequential,
        events: Vec::new(),
        sequence: None,
    };
    let missing = h.events.create(Arc::new(data)).unwrap();
    assert!(h.events.start(missing, Quantization::Immediate).is_err());
    assert_eq!(h.events.state(first), EventState::Playing);
    assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
    h.events.stop(first, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(banks.info(bank).unwrap().residency_leases, 0);
}

#[test]
fn command_child_shares_residency_and_outlives_its_parent() {
    let mut h = Harness::new(32);
    let (bank, reference) = bank_clip(&h, "family", 480);
    let banks = h.audio.banks().clone();
    let mut child = definition(Instrument::Single {
        clip: reference.clone(),
    });
    child.name = "child".into();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(child));
    h.definitions.insert("child".into(), handle);
    let mut parent = definition(Instrument::Single { clip: reference });
    parent.timeline.actions.push(TimelineAction {
        position_seconds: 0.005,
        command: EventCommand::StartEvent {
            event: "child".into(),
            parameters: Default::default(),
        },
    });
    let parent = h.events.create(Arc::new(parent)).unwrap();
    h.events.start(parent, Quantization::Immediate).unwrap();
    h.tick();
    banks.unload(bank).unwrap();
    h.render(241);
    h.tick();
    let child = *h
        .events
        .instances
        .iter()
        .find(|(_, instance)| instance.asset_reference() == "child")
        .unwrap()
        .0;
    assert_eq!(h.events.state(child), EventState::Playing);
    assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
    h.render(239);
    h.tick();
    assert_eq!(h.events.state(parent), EventState::Stopped);
    assert_eq!(h.events.state(child), EventState::Playing);
    assert!(banks.info(bank).unwrap().unloading);
    h.render(481);
    h.tick();
    assert_eq!(h.events.state(child), EventState::Stopped);
    assert!(banks.info(bank).is_err());
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

#[test]
fn stop_before_update_and_controller_drop_release_pending_banks() {
    let mut h = Harness::new(32);
    let (bank, reference) = bank_clip(&h, "stop", 480);
    let banks = h.audio.banks().clone();
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: reference })))
        .unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(banks.info(bank).unwrap().residency_leases, 0);
    h.events.start(id, Quantization::Immediate).unwrap();
    banks.unload(bank).unwrap();
    drop(h.events);
    assert!(banks.info(bank).is_err());
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}
