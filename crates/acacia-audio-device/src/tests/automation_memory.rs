use crate::{AudioMixer, AudioState};
#[cfg(test)]
use acacia_audio_clock::clock::automation::AudioAutomationPoint;
use acacia_audio_clock::clock::automation::AudioAutomationTarget;
use acacia_audio_clock::clock::automation::AutomationCurve;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::CurveShape;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn point(sample: u64, value: f32) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample: sample,
        value,
        shape: CurveShape::Linear,
    }
}

#[test]
fn automation_points_are_admitted_before_copies_and_retained_by_disabled_clones() {
    let memory = AudioMemory::default();
    let points = [point(0, 0.0), point(10, 1.0)];
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            AutomationCurve::new(&points, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations.allocations, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let mut curve = None;
    let operations = measure_memory_operations(|| curve = Some(AutomationCurve::new(&points, &memory).unwrap()));
    let reserved = memory.usage(None).reserved_bytes;
    assert_eq!(reserved, operations.allocated_bytes);
    assert_eq!(operations.deallocations, 0);
    let curve = curve.unwrap();
    let mut copied = None;
    let operations = measure_memory_operations(|| copied = Some(curve.clone()));
    assert_eq!(operations, MemoryOperations::default());
    let mut copied = copied.unwrap();
    drop(curve);
    let operations = measure_memory_operations(|| copied.disable());
    assert_eq!(operations, MemoryOperations::default());
    assert!(copied.points().is_empty());
    assert_eq!(copied.value_at(5), None);
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    drop(copied);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn automation_edits_admit_exact_storage_without_temporary_vectors() {
    let memory = AudioMemory::default();
    let points = [point(0, 0.0), point(10, 1.0)];
    let original = AutomationCurve::new(&points, &memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        memory.set_limit(category, baseline).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                original.with_point(point(5, 0.25), &memory),
                Err(AudioError::MemoryBudget { .. })
            ));
            assert!(matches!(
                original.without_points(10..=10, &memory),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(original.points(), points);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let mut edited = None;
    let operations = measure_memory_operations(|| edited = Some(original.with_point(point(5, 0.25), &memory).unwrap()));
    let edited = edited.unwrap();
    assert_eq!(memory.usage(None).reserved_bytes - baseline, operations.allocated_bytes);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(edited.value_at(5), Some(0.25));
    drop(edited);
    let operations = measure_memory_operations(|| {
        let empty = original.without_points(0..=u64::MAX, &memory).unwrap();
        assert!(empty.points().is_empty());
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn refused_automation_edits_keep_the_live_handle_and_cancel_reclaims_off_thread() {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut engine = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let points = [point(0, 0.0), point(10, 1.0)];
    let handle = mixer
        .schedule_automation(AudioAutomationTarget::BusGain(AudioBusId::MASTER), &points)
        .unwrap();
    let reserved = memory.usage(None).reserved_bytes;
    engine.apply_command(receiver.try_recv().unwrap()).unwrap();
    engine.drain_reclaims();
    memory.set_limit(None, reserved).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            mixer.add_automation_point(handle, point(5, 0.25)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(mixer.automation_points(handle).unwrap(), points);
    assert!(receiver.is_empty());
    mixer.cancel_automation(handle).unwrap();
    assert!(mixer.automation_points(handle).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    let command = receiver.try_recv().unwrap();
    let operations = measure_memory_operations(|| engine.apply_command(command).unwrap());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    engine.drain_reclaims();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn replay_automation_validation_reads_borrowed_points_without_allocations() {
    let points = [point(0, 0.0), point(10, 1.0)];
    let operations = measure_memory_operations(|| {
        AutomationCurve::validate_points(&points).unwrap();
        acacia_audio_clock::engine::validate_automation_points(
            AudioAutomationTarget::BusGain(AudioBusId::MASTER),
            &points,
        )
        .unwrap();
        assert!(
            acacia_audio_clock::engine::validate_automation_points(
                AudioAutomationTarget::VoicePan(acacia_audio_core::AudioVoiceId::from_raw(0)),
                &[point(0, 2.0)]
            )
            .is_err()
        );
        assert!(AutomationCurve::validate_points(&[point(0, 0.0), point(0, 1.0)]).is_err());
    });
    assert_eq!(operations, MemoryOperations::default());
}
