use super::*;

#[test]
fn cpu_request_buffer_immediately_done() {
    let mut registry = ReadbackRegistry::new();
    let data = [1, 2, 3, 4];
    let handle = registry.request_buffer(&data);
    assert_eq!(registry.poll(handle, None), Some(ReadbackStatus::Done));
    assert_eq!(registry.get_data(handle), Ok(data.as_slice()));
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
    assert_eq!(registry.image_size(handle), Err(ReadbackError::NotReady));
    assert_eq!(registry.get_data(handle), Err(ReadbackError::NotReady));
    assert!(registry.fail(handle, ReadbackError::ScreenNotCopyable));
    assert_eq!(
        registry.poll(handle, None),
        Some(ReadbackStatus::Failed(ReadbackError::ScreenNotCopyable))
    );
    assert_eq!(registry.get_data(handle), Err(ReadbackError::ScreenNotCopyable));
    assert!(
        !registry.fail(handle, ReadbackError::GpuFailure),
        "only a pending request fails"
    );
    assert_eq!(registry.get_data(handle), Err(ReadbackError::ScreenNotCopyable));
}

#[test]
fn failing_a_released_or_finished_request_does_nothing() {
    let mut registry = ReadbackRegistry::new();
    let done = registry.request_buffer(&[1]);
    let released = registry.request_pending();
    assert!(registry.release(released));

    assert!(!registry.fail(done, ReadbackError::GpuFailure));
    assert_eq!(registry.status(done), Some(ReadbackStatus::Done));
    assert!(!registry.fail(released, ReadbackError::GpuFailure));
    assert_eq!(registry.status(released), None);
    assert_eq!(registry.get_data(released), Err(ReadbackError::AlreadyReleased));
}

mod texture;
