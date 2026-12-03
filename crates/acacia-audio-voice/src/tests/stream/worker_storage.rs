use super::*;

#[test]
fn worker_storage_splits_one_charge_into_its_four_owners() {
    let memory = AudioMemory::default();
    let streams = Some(AudioMemoryCategory::Streams);
    let storage = WorkerStorage::new(4, &memory).unwrap();
    assert_eq!(memory.usage(streams).reserved_bytes, WorkerStorage::bytes(4));
    let release = |reservation: MemoryReservation| {
        let before = memory.usage(streams).reserved_bytes;
        drop(reservation);
        before - memory.usage(streams).reserved_bytes
    };
    let WorkerStorage {
        driver,
        shared,
        queue,
        counter,
    } = storage;
    assert_eq!(release(driver), arc_storage_bytes::<StreamDriver>() as u64);
    assert_eq!(release(counter), arc_storage_bytes::<StreamCounter>() as u64);
    assert_eq!(release(queue), WorkerStorage::bytes(4) - WorkerStorage::bytes(0));
    // The driver's shared state and the reservation handle that decoders
    // and priming signals keep after the driver is gone.
    assert_eq!(
        release(shared),
        (arc_storage_bytes::<SharedDriver>() + arc_storage_bytes::<MemoryReservation>()) as u64
    );
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
