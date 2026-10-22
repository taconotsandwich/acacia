use super::*;

#[test]
fn registry_skips_device_refresh_when_descriptors_are_unchanged() {
    let mut registry = InputProviderRegistry::new();
    registry.add(Box::new(MockProvider::with_keyboard_and_mouse()));
    let cached_ptr = registry.devices.as_ptr();
    let cached_capacity = registry.devices.capacity();

    assert!(!registry.refresh_devices());

    assert_eq!(registry.devices.as_ptr(), cached_ptr);
    assert_eq!(registry.devices.capacity(), cached_capacity);
    assert_eq!(registry.devices.len(), 2);
}

include!("platform_users.rs");
