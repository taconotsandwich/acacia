use super::*;

#[test]
fn packed_delays_preserve_every_channel_and_scalar_bit_pattern() {
    for signal in [
        GraphSignal::Float,
        GraphSignal::Integer,
        GraphSignal::Boolean,
        GraphSignal::Trigger,
        GraphSignal::Audio { channels: 1 },
        GraphSignal::Audio { channels: 12 },
        GraphSignal::Audio { channels: 64 },
    ] {
        let value = |step: usize| match signal {
            GraphSignal::Float => Sample::Float(if step.is_multiple_of(2) { -0.0 } else { -0.125 }),
            GraphSignal::Integer => Sample::Integer(if step.is_multiple_of(2) { i32::MIN } else { i32::MAX }),
            GraphSignal::Boolean => Sample::Boolean(step.is_multiple_of(2)),
            GraphSignal::Trigger => Sample::Trigger(step.is_multiple_of(3)),
            GraphSignal::Audio { channels } => Sample::Audio(std::array::from_fn(|index| {
                if index < usize::from(channels) {
                    (step * 100 + index) as f32 * 0.001
                } else {
                    0.0
                }
            })),
        };
        let mut history = History::new(signal, 3, &AudioMemory::default()).unwrap();
        assert_eq!(history.samples.len(), 3 * history.channels);
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            for step in 0..20 {
                let expected = if step < 3 {
                    Sample::zero(signal)
                } else {
                    value(step - 3)
                };
                let mut actual = Sample::zero(signal);
                history.read_into(&mut actual);
                assert_eq!(actual, expected);
                if let (Sample::Float(actual), Sample::Float(expected)) = (actual, expected) {
                    assert_eq!(actual.to_bits(), expected.to_bits());
                }
                history.push(&value(step));
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
}

#[test]
fn graph_delay_admits_packed_history_before_allocation_and_releases_it() {
    let memory = AudioMemory::default();
    let signal = GraphSignal::Audio { channels: 12 };
    let bytes = 7 * 12 * size_of::<u32>() as u64;
    memory.set_limit(None, bytes - 1).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            History::new(signal, 7, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        for (signal, frames) in [
            (signal, 0),
            (GraphSignal::Audio { channels: 0 }, 1),
            (GraphSignal::Audio { channels: u16::MAX }, 1),
        ] {
            assert!(matches!(
                History::new(signal, frames, &memory),
                Err(AudioError::InvalidParameter { .. })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let mut history = History::new(signal, 7, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let value = Sample::Audio(std::array::from_fn(
        |index| {
            if index < 12 { index as f32 * 0.01 } else { 0.0 }
        },
    ));
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for _ in 0..7 {
            let mut oldest = value;
            history.read_into(&mut oldest);
            assert_eq!(oldest, Sample::zero(signal));
            history.push(&value);
        }
        let mut oldest = Sample::zero(signal);
        history.read_into(&mut oldest);
        assert_eq!(oldest, value);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(history);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
