use super::*;
use acacia_audio_core::engine::AudioClipInternal;

#[test]
fn granular_snapshot_rejects_invalid_history_before_mutating_the_source() {
    let clip = AudioClip::buffered(vec![0.3; 73].into(), 24000, 1, 73, 73.0 / 24000.0);
    let memory = acacia_audio_core::AudioMemory::default();
    let options = AudioGranularOptions {
        grains_per_second: 913.0,
        ..Default::default()
    };
    let mut source = Granulator::new(&clip, options, &memory).unwrap();
    for _ in 0..37 {
        source.sample(48000, 0.731);
    }
    let mut original = vec![0; source.snapshot_size().unwrap()];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(
            source.write_snapshot(&mut original.as_mut_slice()).unwrap(),
            original.len()
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for fault in 0..16 {
        let (magic, mut state): ([u8; 4], State<Vec<Option<Grain>>>) = postcard::from_bytes(&original).unwrap();
        match fault {
            0 => state.channels = 0,
            1 => state.rate += 1,
            2 => state.samples += 1,
            3 => state.options.seed += 1,
            4 => {
                state.grains.pop();
            }
            5 => state.position = f64::NAN,
            6 => state.position = 74.0,
            7 => state.seek_target = -1.0,
            8 => state.spawn_phase = f64::INFINITY,
            9 => state.noise = 0,
            10 => state.grains[0].as_mut().unwrap().position = f64::NAN,
            11 => state.grains[0].as_mut().unwrap().step = f64::INFINITY,
            12 => state.grains[0].as_mut().unwrap().frames = 1,
            13 => state.grains[0].as_mut().unwrap().age = u32::MAX,
            14 => state.grains[0].as_mut().unwrap().gains[0] = f32::NAN,
            15 => state.grains[0].as_mut().unwrap().gains[1] = 4.1,
            _ => unreachable!(),
        }
        let invalid = postcard::to_allocvec(&(magic, state)).unwrap();
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            assert!(source.load_snapshot(&invalid).is_err(), "fault {fault}");
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        let mut actual = vec![0; original.len()];
        source.write_snapshot(&mut actual.as_mut_slice()).unwrap();
        assert_eq!(actual, original);
    }
    let mut restored = Granulator::new(&clip, options, &memory).unwrap();
    memory.set_limit(None, memory.usage(None).reserved_bytes).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        restored.load_snapshot(&original).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for _ in 0..919 {
        assert_eq!(source.sample(48000, 1.371), restored.sample(48000, 1.371));
    }
    source.publish();
    restored.publish();
    assert_eq!(source.monitor().read(), restored.monitor().read());
}
