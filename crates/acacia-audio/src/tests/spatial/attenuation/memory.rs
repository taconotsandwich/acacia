use super::*;
use crate::test_allocation::measure_memory_operations;

fn model() -> AttenuationModel {
    AttenuationModel::Custom {
        curve: vec![(0.0, 1.0), (10.0, 0.25), (20.0, 0.0)],
    }
}

#[test]
fn custom_attenuation_refuses_before_copying_and_shares_until_final_release() {
    let memory = AudioMemory::default();
    let model = model();
    let bytes = (model.copy_storage_bytes() + arc_storage_bytes::<Shared>()) as u64;
    memory.set_limit(None, bytes - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedAttenuation::copy(&model, &memory),
            Err(AudioError::MemoryBudget { requested, .. }) if requested == bytes
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let mut prepared = None;
    let operations = measure_memory_operations(|| {
        prepared = Some(PreparedAttenuation::copy(&model, &memory).unwrap());
    });
    assert_eq!(
        operations.allocated_bytes - operations.deallocated_bytes,
        bytes
    );
    let prepared = prepared.unwrap();
    let mut retained = None;
    let operations = measure_memory_operations(|| retained = Some(prepared.clone()));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert_eq!(retained.as_deref(), Some(&model));
    assert_eq!(retained.as_ref().unwrap().evaluate(5.0, 0.0, 20.0), 0.625);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_attenuation_admits_moved_capacity_and_separate_memory_owners() {
    let memory = AudioMemory::default();
    let other = AudioMemory::default();
    let mut curve = Vec::with_capacity(128);
    curve.extend([(0.0, 1.0), (10.0, 0.0)]);
    let pointer = curve.as_ptr();
    let prepared = PreparedAttenuation::new(AttenuationModel::Custom { curve }, &memory).unwrap();
    let bytes = (128 * size_of::<(f32, f32)>() + arc_storage_bytes::<Shared>()) as u64;
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let AttenuationModel::Custom { curve } = prepared.as_ref() else {
        unreachable!()
    };
    assert_eq!(curve.as_ptr(), pointer);
    other.set_limit(None, 0).unwrap();
    assert!(matches!(
        PreparedAttenuation::copy(&prepared, &other),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn builtin_and_empty_attenuation_need_no_heap_storage_or_budget() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let models = [
        AttenuationModel::Linear,
        AttenuationModel::Inverse,
        AttenuationModel::InverseSquared,
        AttenuationModel::Logarithmic,
        AttenuationModel::Custom { curve: Vec::new() },
    ];
    let operations = measure_memory_operations(|| {
        for model in models {
            let prepared = PreparedAttenuation::new(model, &memory).unwrap();
            let retained = prepared.clone();
            assert_eq!(prepared, retained);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn refused_spatial_command_keeps_its_curve_until_the_caller_releases_it() {
    let (sender, _receiver) = crossbeam_channel::bounded(0);
    let audio = crate::AudioState::new(sender, &crate::AudioConfig::default());
    let memory = audio.memory();
    let before = memory.usage(None).reserved_bytes;
    let spatial = crate::SpatialParams {
        attenuation_model: model(),
        ..Default::default()
    }
    .prepare(&memory)
    .unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > before);
    let rejected = audio
        .try_send(crate::AudioCommand::SetVoiceSpatial {
            voice_id: crate::VoiceId(7),
            spatial,
        })
        .unwrap_err();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(rejected);
    assert_eq!(memory.usage(None).reserved_bytes, before);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn playback_controller_and_queued_voice_share_one_prepared_attenuation() {
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = crate::AudioState::new(sender, &crate::AudioConfig::default());
    let clip = crate::AudioClip::buffered(Arc::from([0.25; 64]), 48_000, 1, 64, 0.0);
    let id = audio
        .play(
            &clip,
            &crate::PlayOptions {
                placement: Some(crate::Placement::At3D(glam::Vec3::Z)),
                attenuation: Some(crate::Attenuation {
                    model: model(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    let crate::AudioCommand::PlayVoice { start, .. } = receiver.recv().unwrap() else {
        panic!("voice start")
    };
    let controller = audio
        .voice_pool
        .virtual_voices
        .iter()
        .find(|voice| voice.id == id)
        .unwrap();
    let queued = start.spatial.as_ref().unwrap();
    assert!(std::ptr::eq(
        controller.attenuation_model.as_ref(),
        queued.attenuation_model.as_ref()
    ));
    assert_eq!(queued.attenuation_model, model());
}
