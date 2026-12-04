use super::*;

#[test]
fn cpu_request_buffer_immediately_done() {
    let mut registry = ReadbackRegistry::new();
    let data = [1, 2, 3, 4];
    let handle = registry.request_buffer(&data);
    assert_eq!(registry.poll(handle, None), Some(ReadbackStatus::Done));
    assert_eq!(registry.get_data(handle), Some(data.as_slice()));
}

#[test]
fn every_status_reads_back_from_its_code() {
    for status in [ReadbackStatus::Pending, ReadbackStatus::Done, ReadbackStatus::Error] {
        assert_eq!(ReadbackStatus::from_u8(status as u8), Some(status));
    }
    assert_eq!(ReadbackStatus::from_u8(3), None);
}

#[test]
fn release_invalidates_request() {
    let mut registry = ReadbackRegistry::new();
    let handle = registry.request_buffer(&[1]);
    assert!(registry.release(handle));
    assert_eq!(registry.poll(handle, None), None);
}

#[test]
fn a_pending_request_waits_until_it_is_failed() {
    let mut registry = ReadbackRegistry::new();
    let handle = registry.request_pending();

    assert_eq!(registry.poll(handle, None), Some(ReadbackStatus::Pending));
    assert_eq!(registry.status(handle), Some(ReadbackStatus::Pending));
    assert_eq!(registry.image_size(handle), None);
    assert!(registry.fail(handle));
    assert_eq!(registry.poll(handle, None), Some(ReadbackStatus::Error));
    assert_eq!(registry.get_data(handle), None);
    assert!(!registry.fail(handle), "only a pending request fails");
}

#[test]
fn failing_a_released_or_finished_request_does_nothing() {
    let mut registry = ReadbackRegistry::new();
    let done = registry.request_buffer(&[1]);
    let released = registry.request_pending();
    assert!(registry.release(released));

    assert!(!registry.fail(done));
    assert_eq!(registry.status(done), Some(ReadbackStatus::Done));
    assert!(!registry.fail(released));
    assert_eq!(registry.status(released), None);
}

mod texture;
