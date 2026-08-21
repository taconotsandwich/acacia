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
fn release_invalidates_request() {
    let mut registry = ReadbackRegistry::new();
    let handle = registry.request_buffer(&[1]);
    assert!(registry.release(handle));
    assert_eq!(registry.poll(handle, None), None);
}
