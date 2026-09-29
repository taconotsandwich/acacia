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
            GraphSignal::Integer => Sample::Integer(if step.is_multiple_of(2) {
                i32::MIN
            } else {
                i32::MAX
            }),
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
        let mut history = History::new(signal, 3);
        assert_eq!(history.samples.len(), 3 * history.channels);
        let memory = crate::test_allocation::measure_memory_operations(|| {
            for step in 0..20 {
                let expected = if step < 3 {
                    Sample::zero(signal)
                } else {
                    value(step - 3)
                };
                let actual = history.read();
                assert_eq!(actual, expected);
                if let (Sample::Float(actual), Sample::Float(expected)) = (actual, expected) {
                    assert_eq!(actual.to_bits(), expected.to_bits());
                }
                history.push(value(step));
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
}
