use super::*;

#[test]
fn a_suspended_producer_cannot_block_the_consumer() {
    let (sender, mut receiver) = runtime_channel(1);
    sender.try_send(25u64).unwrap();
    let producer = sender.0.lock().unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(receiver.pop().unwrap(), 25);
        assert!(receiver.pop().is_err());
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(sender.try_send(50u64).is_err());
    drop(producer);
    sender.try_send(50u64).unwrap();
}
