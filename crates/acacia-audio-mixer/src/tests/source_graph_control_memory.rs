use super::*;
use crate::{GraphInterfacePin, GraphPin};
use acacia_audio_core::AudioMemory;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn pins() -> [GraphInterfacePin; 1] {
    [GraphInterfacePin {
        name: "gain".into(),
        signal: GraphSignal::Float,
        source: GraphPin::new(1, "out"),
    }]
}

#[test]
fn graph_control_storage_refuses_before_allocation_and_follows_both_queue_halves() {
    let memory = AudioMemory::default();
    let pins = pins();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PendingControls::new(4, &pins, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        for capacity in [0, 4097, usize::MAX] {
            assert!(matches!(
                PendingControls::new(capacity, &pins, &memory),
                Err(AudioError::InvalidParameter { .. })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let (pending, control) = PendingControls::new(4, &pins, &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert!(bytes > 4 * size_of::<Event>() as u64);
    drop(pending);
    let control_only = memory.usage(None).reserved_bytes;
    assert!(control_only > 0 && control_only < bytes);
    drop(control);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PendingControls::new(4, &pins, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let (pending, control) = PendingControls::new(4, &pins, &memory).unwrap();
    drop(control);
    let pending_only = memory.usage(None).reserved_bytes;
    assert!(pending_only > 0 && pending_only < bytes);
    assert!(pending_only + control_only > bytes);
    drop(pending);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut named = pins.clone();
    named[0].name.push_str(&"input".repeat(40));
    named[0].source.pin.push_str(&"port".repeat(30));
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PendingControls::new(4, &named, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, bytes + 320).unwrap();
    let pair = PendingControls::new(4, &named, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes + 320);
    drop(pair);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn graph_controls_use_reserved_capacity_after_the_controller_is_dropped() {
    let memory = AudioMemory::default();
    let (mut pending, mut control) = PendingControls::new(2, &pins(), &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    memory.set_limit(None, bytes).unwrap();
    let mut values = [Sample::Float(0.0)];
    let operations = measure_memory_operations(|| {
        control
            .send("gain", Some(GraphValue::Float(0.8)), 8)
            .unwrap();
        control
            .send("gain", Some(GraphValue::Float(0.3)), 3)
            .unwrap();
        assert!(matches!(
            control.send("gain", Some(GraphValue::Float(0.1)), 1),
            Err(AudioError::CommandQueueFull)
        ));
        pending.apply(2, &mut values);
        assert_eq!(values[0], Sample::Float(0.0));
        pending.apply(3, &mut values);
        assert_eq!(values[0], Sample::Float(0.3));
        control
            .send("gain", Some(GraphValue::Float(0.9)), 8)
            .unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(control);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0 && retained < bytes);
    let operations = measure_memory_operations(|| {
        pending.apply(8, &mut values);
        assert_eq!(values[0], Sample::Float(0.9));
        assert!(pending.is_empty());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(pending);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
