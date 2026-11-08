use super::MetalDevice;

fn assert_send_sync<T: Send + Sync>() {}

/// The device is Send and Sync because its fields are; no impl of its own asserts it.
#[test]
fn the_device_is_send_and_sync_through_its_fields() {
    assert_send_sync::<MetalDevice>();
}
