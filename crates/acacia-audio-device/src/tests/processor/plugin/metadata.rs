use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

#[test]
fn plugin_metadata_and_library_account_for_all_retained_host_allocations() {
    let fixture = AudioPluginFixture::new(0);
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mut registry = AudioProcessorRegistry::default();
    let mut plugin = None;
    let operations = measure_memory_operations(|| {
        plugin = Some(load(&mut registry, &mut audio, &fixture.path).unwrap());
    });
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(
        retained - baseline,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    let plugin = plugin.unwrap();
    assert_eq!(registry.plugin(plugin).unwrap().name(), "fixture");
    assert_eq!(
        registry.plugin(plugin).unwrap().path(),
        fixture.path.canonicalize().unwrap()
    );
    assert_eq!(registry.plugin(plugin).unwrap().processors().len(), 2);
    let operations = measure_memory_operations(|| registry.unload_plugin(&mut audio, plugin).unwrap());
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocated_bytes, retained - baseline);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(fixture.counts(), [[0, 0, 2, 2]]);
}

#[test]
fn plugin_budget_refusal_precedes_path_copies_and_library_initialization() {
    let fixture = AudioPluginFixture::new(0);
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mut registry = AudioProcessorRegistry::default();
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        memory
            .set_limit(category, memory.usage(category).reserved_bytes)
            .unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                load(&mut registry, &mut audio, &fixture.path),
                Err(acacia_audio_core::AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations, MemoryOperations::default());
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        assert_eq!(registry.plugins().len(), 0);
        assert_eq!(registry.iter().len(), 0);
        assert!(fixture.counts().is_empty());
        memory.set_limit(category, u64::MAX).unwrap();
    }
}

#[test]
fn partial_plugin_metadata_admission_releases_every_prepared_owner() {
    let fixture = AudioPluginFixture::new(0);
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mut registry = AudioProcessorRegistry::default();
    let plugin = load(&mut registry, &mut audio, &fixture.path).unwrap();
    let needed = memory.usage(None).reserved_bytes - baseline;
    registry.unload_plugin(&mut audio, plugin).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let used = memory.usage(category).reserved_bytes;
        for allowance in [needed / 2, needed - 1] {
            memory.set_limit(category, used + allowance).unwrap();
            let operations = measure_memory_operations(|| {
                assert!(matches!(
                    load(&mut registry, &mut audio, &fixture.path),
                    Err(acacia_audio_core::AudioError::MemoryBudget { .. })
                ));
            });
            assert!(operations.allocations > 0);
            assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
            assert_eq!(memory.usage(None).reserved_bytes, baseline);
            assert_eq!(registry.plugins().len(), 0);
            assert_eq!(registry.iter().len(), 0);
            assert!(
                audio
                    .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("position")))
                    .is_err()
            );
            let last = *fixture.counts().last().unwrap();
            assert_eq!(last[0], 0);
            assert_eq!(last[2], last[3], "every returned context was released");
        }
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let plugin = load(&mut registry, &mut audio, &fixture.path).unwrap();
    registry.unload_plugin(&mut audio, plugin).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn plugin_library_charge_survives_registry_drop_until_the_last_instance_is_destroyed() {
    let fixture = AudioPluginFixture::new(0);
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let memory = audio.memory();
    let instance_memory = AudioMemory::default();
    let baseline = memory.usage(None).reserved_bytes;
    let mut registry = AudioProcessorRegistry::default();
    load(&mut registry, &mut audio, &fixture.path).unwrap();
    let gain = registry.find("gain").unwrap();
    let position = registry.find("position").unwrap();
    let mut instance = registry
        .get(gain)
        .unwrap()
        .effect()
        .unwrap()
        .create(4, 2, 48_000, &instance_memory)
        .unwrap();
    for id in [gain, position] {
        drop(registry.unregister(&mut audio, id).unwrap());
    }
    drop(registry);
    assert!(memory.usage(None).reserved_bytes > baseline);
    assert!(instance_memory.usage(None).reserved_bytes > 0);
    assert!(
        fixture.counts().is_empty(),
        "foreign code remains loaded through its instance"
    );
    let mut samples = [1.0; 8];
    instance.process(&mut samples, 4, 2, 48_000, None);
    assert_eq!(samples, [2.0; 8]);
    drop(instance);
    assert_eq!(fixture.counts(), [[1, 1, 2, 2]]);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(instance_memory.usage(None).reserved_bytes, 0);
}
