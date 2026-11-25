use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_clock::Fade;
use acacia_audio_clock::SendTap;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::config::{BusConfig, SendConfig, VcaConfig};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn config() -> AudioConfig {
    AudioConfig {
        buses: vec![
            BusConfig {
                name: "Singing".into(),
                vca: Some("Performers".into()),
                ..Default::default()
            },
            BusConfig {
                name: "Room".into(),
                ..Default::default()
            },
        ],
        vcas: vec![VcaConfig {
            name: "Performers".into(),
            volume_db: -6.0,
        }],
        sends: vec![SendConfig {
            source: "Singing".into(),
            target: "Room".into(),
            level: 0.5,
            tap: SendTap::PostFader,
        }],
        ..Default::default()
    }
}

#[test]
fn mixer_control_tables_and_owned_names_account_for_retained_allocations() {
    let config = config();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let fixture = MixerFixture::new(sender, &config);
    fixture.processors().unwrap();
    let memory = fixture.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mut mixer = None;
    let operations = measure_memory_operations(|| {
        mixer = Some(AudioMixer::new(fixture.parts(), &config).unwrap());
    });
    assert_eq!(
        memory.usage(None).reserved_bytes - baseline,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    let mut mixer = mixer.unwrap();
    let singing = mixer.find_bus("Singing").unwrap();
    let room = mixer.find_bus("Room").unwrap();
    let performers = mixer.find_vca("Performers").unwrap();
    assert_eq!(mixer.buses().len(), 3);
    assert_eq!(mixer.vcas().len(), 1);
    assert_eq!(mixer.bus(singing).unwrap().vca, Some(performers));
    assert_eq!(mixer.vca(performers).unwrap().name, "Performers");
    assert!(
        mixer
            .layout
            .send_index(singing, room, SendTap::PostFader)
            .is_some()
    );
    drop(config);
    assert_eq!(mixer.bus(singing).unwrap().path, "Singing");
    mixer
        .set_vca_volume(performers, 0.25, Fade::default())
        .unwrap();
    assert_eq!(mixer.vca_volume(performers), Some(0.25));
    assert!(
        matches!(receiver.try_recv().unwrap(), AudioCommand::SetVcaVolume { volume, .. } if volume == 0.25)
    );
    drop(mixer);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn mixer_control_quota_failure_releases_partial_tables_and_names() {
    let config = config();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let fixture = MixerFixture::new(sender, &config);
    fixture.processors().unwrap();
    let memory = fixture.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let needed = memory.usage(None).reserved_bytes - baseline;
    drop(mixer);
    for category in [None, Some(acacia_audio_core::AudioMemoryCategory::Dsp)] {
        let category_baseline = memory.usage(category).reserved_bytes;
        memory.set_limit(category, category_baseline).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                AudioMixer::new(fixture.parts(), &config),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations.allocations, 0);
        for allowance in [needed / 2, needed - 1] {
            memory
                .set_limit(category, category_baseline + allowance)
                .unwrap();
            let operations = measure_memory_operations(|| {
                assert!(matches!(
                    AudioMixer::new(fixture.parts(), &config),
                    Err(AudioError::MemoryBudget { .. })
                ));
            });
            assert!(operations.allocations > 0);
            assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
            assert_eq!(memory.usage(None).reserved_bytes, baseline);
            assert!(receiver.is_empty());
        }
        memory
            .set_limit(category, category_baseline + needed)
            .unwrap();
        let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
        drop(mixer);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        memory.set_limit(category, u64::MAX).unwrap();
    }
}

#[test]
fn dropping_mixer_tables_preserves_only_exported_meter_and_layout_storage() {
    let config = config();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let fixture = MixerFixture::new(sender, &config);
    fixture.processors().unwrap();
    let memory = fixture.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let meter = Arc::clone(&mixer.resources.meters[1]);
    let layout = Arc::clone(&mixer.resources.mix_layout);
    let before = memory.usage(None).reserved_bytes;
    let operations = measure_memory_operations(|| drop(mixer));
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(before - retained, operations.deallocated_bytes);
    assert!(retained > baseline);
    meter.update(&[0.25; 16], 2, config.sample_rate);
    assert_eq!(meter.read().rms_level(), 0.25);
    assert_eq!(layout.channels(), 2);
    let operations = measure_memory_operations(|| drop(layout));
    assert_eq!(
        retained - memory.usage(None).reserved_bytes,
        operations.deallocated_bytes
    );
    drop(meter);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn failed_mixer_creation_does_not_publish_a_new_registry() {
    let config = config();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let probe = MixerFixture::new(sender.clone(), &config);
    let memory = probe.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mixer = AudioMixer::new(probe.parts(), &config).unwrap();
    let needed = memory.usage(None).reserved_bytes - baseline;
    drop(mixer);
    drop(probe);
    let fixture = MixerFixture::new(sender, &config);
    let memory = fixture.memory();
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline + needed - 1).unwrap();
    assert!(matches!(
        AudioMixer::new(fixture.parts(), &config),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}
