use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[cfg(feature = "wav")]
use acacia_benchmark_support::midi_dls_fixture as fixtures;

#[test]
fn bank_definition_storage_covers_capacity_and_follows_shared_owners() {
    let memory = AudioMemory::default();
    let sample = clip();
    memory.admit([&sample]).unwrap();
    let sample_records = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    let mut inputs = None;
    let definitions = measure_memory_operations(|| {
        let mut definition = instrument();
        definition.name.reserve(1024);
        definition.regions.reserve(64);
        inputs = Some((vec![sample.clone(), sample.clone()], vec![definition]));
    });
    let (samples, instruments) = inputs.unwrap();
    let mut bank = None;
    let construction = measure_memory_operations(|| {
        bank =
            Some(MidiSampleBank::new(&memory, samples, instruments, Default::default()).unwrap());
    });
    let retained = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    assert!(
        retained - sample_records
            >= definitions.allocated_bytes - definitions.deallocated_bytes
                + construction.allocated_bytes
                - construction.deallocated_bytes
    );
    assert_eq!(memory.samples().pcm_bytes, 256);
    let bank = bank.unwrap();
    assert_eq!(bank.0.sample_sources, [0, 0]);
    let shared = bank.clone();
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        retained
    );
    let exported = shared.samples()[1].clone();
    drop(sample);
    drop(bank);
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        retained
    );
    drop(shared);
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        sample_records
    );
    assert_eq!(memory.samples().pcm_bytes, 256);
    drop(exported);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn bank_retains_the_catalog_after_caller_drops_memory_and_rejects_without_allocating() {
    let memory = AudioMemory::default();
    let bank = MidiSampleBank::new(
        &memory,
        vec![clip()],
        vec![instrument()],
        Default::default(),
    )
    .unwrap();
    drop(memory);
    let memory = &bank.0._owner;
    assert_eq!(memory.samples().pcm_bytes, 256);
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let baseline = memory.usage(category).reserved_bytes;
        memory.set_limit(category, baseline).unwrap();
        let samples = vec![bank.samples()[0].clone()];
        let instruments = vec![instrument()];
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                MidiSampleBank::new(memory, samples, instruments, Default::default()),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(memory.usage(category).reserved_bytes, baseline);
        assert_eq!(bank.instrument(0, 0, false).unwrap().regions.len(), 1);
        memory.set_limit(category, u64::MAX).unwrap();
    }
}

#[test]
fn bank_replay_reserves_before_reconstruction_and_retains_shared_pcm_once() {
    let memory = AudioMemory::default();
    let sample = clip();
    let source = MidiSampleBank::new(
        &memory,
        vec![sample.clone(), sample],
        vec![instrument()],
        Default::default(),
    )
    .unwrap();
    let saved = serde_json::to_vec(&recording::BorrowedBank::capture(&source)).unwrap();
    let memory = AudioMemory::default();
    let recorded: recording::RecordedBank = serde_json::from_slice(&saved).unwrap();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            recorded.prepare(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    for limit in [511, 512] {
        memory
            .set_limit(Some(AudioMemoryCategory::Samples), limit)
            .unwrap();
        let recorded: recording::RecordedBank = serde_json::from_slice(&saved).unwrap();
        let result = recorded.prepare(&memory);
        if limit == 511 {
            assert!(matches!(result, Err(AudioError::MemoryBudget { .. })));
        } else {
            let bank = result.unwrap();
            assert_eq!(memory.samples().pcm_bytes, 256);
            assert_eq!(bank.0.sample_sources, [0, 0]);
            assert_eq!(bank.instruments()[0].name, source.instruments()[0].name);
            assert_eq!(bank.decoded_bytes(), source.decoded_bytes());
        }
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[cfg(feature = "wav")]
#[test]
fn dls_preparation_budget_rejects_before_allocation_and_cleans_partial_decode() {
    let bytes = fixtures::simple();
    let reference = AudioMemory::default();
    let bank = MidiSampleBank::from_dls(&reference, &bytes, Default::default()).unwrap();
    let peak = reference.usage(None).peak_bytes;
    drop(bank);
    assert_eq!(reference.usage(None).reserved_bytes, 0);
    for limit in [0, peak - 1, peak] {
        let memory = AudioMemory::default();
        memory.set_limit(None, limit).unwrap();
        let mut result = None;
        let operations = measure_memory_operations(|| {
            result = Some(MidiSampleBank::from_dls(
                &memory,
                &bytes,
                Default::default(),
            ));
        });
        if limit < peak {
            assert!(matches!(
                result.unwrap(),
                Err(AudioError::MemoryBudget { .. })
            ));
            if limit == 0 {
                assert_eq!(operations.allocations, 0);
            }
        } else {
            let bank = result.unwrap().unwrap();
            assert_eq!(bank.decoded_bytes(), 16);
            assert_eq!(memory.samples().pcm_bytes, 16);
        }
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    let first = fixtures::wave(8, &[0, 128, 255, 64], &[]);
    let second = fixtures::wave(24, &[0, 0, 0], &[]);
    let corrupt = fixtures::collection(
        &[fixtures::region(0, &[], &[])],
        &[],
        &[0, first.len() as u32],
        &[first, second].concat(),
    );
    let memory = AudioMemory::default();
    assert!(matches!(
        MidiSampleBank::from_dls(&memory, &corrupt, Default::default()),
        Err(AudioError::UnsupportedFormat(_))
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert!(memory.usage(Some(AudioMemoryCategory::Samples)).peak_bytes > 0);
}
