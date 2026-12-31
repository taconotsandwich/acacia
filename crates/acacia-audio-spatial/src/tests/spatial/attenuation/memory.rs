#[path = "model.rs"]
mod fixture;
use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use fixture::model;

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
    assert_eq!(operations.allocated_bytes - operations.deallocated_bytes, bytes);
    let prepared = prepared.unwrap();
    let mut retained = None;
    let operations = measure_memory_operations(|| retained = Some(prepared.clone()));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert_eq!(retained.as_deref(), Some(&model));
    assert_eq!(
        crate::engine::attenuation_gain(retained.as_ref().unwrap(), 5.0, 0.0, 20.0),
        0.625
    );
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_attenuation_admits_moved_capacity_and_separate_memory_owners() {
    let memory = AudioMemory::default();
    let other = AudioMemory::default();
    let mut curve = Vec::with_capacity(128);
    curve.extend([(0.0, 1.0), (10.0, 0.0)].map(AudioAttenuationPoint::from));
    let pointer = curve.as_ptr();
    let prepared = PreparedAttenuation::new(AudioAttenuationMode::Custom { curve }, &memory).unwrap();
    let bytes = (128 * size_of::<AudioAttenuationPoint>() + arc_storage_bytes::<Shared>()) as u64;
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let AudioAttenuationMode::Custom { curve } = prepared.as_ref() else {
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
        AudioAttenuationMode::Linear,
        AudioAttenuationMode::Inverse,
        AudioAttenuationMode::InverseSquared,
        AudioAttenuationMode::Logarithmic,
        AudioAttenuationMode::Custom { curve: Vec::new() },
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
