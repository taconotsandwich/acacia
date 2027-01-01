use super::*;
use acacia_audio_mixer::config::AudioMixerSettings;

#[test]
fn plugin_registry_budget_failure_publishes_no_partial_factories_and_keeps_existing_entries() {
    let fixture = AudioPluginFixture::new(0);
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let memory = audio.memory();
    let counts = Arc::new(Counters::default());
    let parameters = parameters();
    let descriptor = descriptor(&counts, &parameters);
    let mut registry = AudioProcessorRegistry::default();
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let existing = unsafe { registry.register_effect("existing", &descriptor, &memory) }.unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline).unwrap();
    assert!(matches!(
        load(&mut registry, &mut audio, &fixture.path),
        Err(acacia_audio_core::AudioError::MemoryBudget { .. })
    ));
    assert_eq!(registry.plugins().len(), 0);
    assert_eq!(registry.iter().len(), 1);
    assert_eq!(registry.find("existing"), Some(existing));
    assert!(registry.find("gain").is_none());
    assert!(registry.find("position").is_none());
    assert!(
        audio
            .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("position")))
            .is_err()
    );
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert!(
        fixture.counts().is_empty(),
        "quota admission precedes opening the library"
    );
    memory.set_limit(None, u64::MAX).unwrap();
    let plugin = load(&mut registry, &mut audio, &fixture.path).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    registry.unload_plugin(&mut audio, plugin).unwrap();
    let before = memory.usage(None).reserved_bytes;
    // Registry capacity can remain for the pre-existing processor; one byte
    // short of a complete load forces rollback after some preparation succeeds.
    memory.set_limit(None, retained - 1).unwrap();
    assert!(matches!(
        load(&mut registry, &mut audio, &fixture.path),
        Err(acacia_audio_core::AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, before);
    assert_eq!(registry.plugins().len(), 0);
    assert_eq!(registry.iter().len(), 1);
    assert_eq!(registry.find("existing"), Some(existing));
    assert!(
        audio
            .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("position")))
            .is_err()
    );
    let counts_after_failure = *fixture.counts().last().unwrap();
    assert_eq!(counts_after_failure[0], 0);
    assert_eq!(counts_after_failure[2], counts_after_failure[3]);
    memory.set_limit(None, u64::MAX).unwrap();
    let plugin = load(&mut registry, &mut audio, &fixture.path).unwrap();
    registry.unload_plugin(&mut audio, plugin).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, before);
    drop(registry.unregister(&mut audio, existing).unwrap());
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[path = "metadata.rs"]
mod metadata;
