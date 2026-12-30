use std::{
    ffi::CStr,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use ash::vk;

use super::{
    PlatformSurfaceExtensions, SharedInstanceSlot, VulkanInstance, enabled_surface_extensions, minimum_api_version,
    negotiate_instance_api_version,
};

fn extension(name: &CStr) -> vk::ExtensionProperties {
    vk::ExtensionProperties::default()
        .extension_name(name)
        .expect("the Vulkan extension name fits")
}

#[test]
fn instance_wrapper_is_send_and_sync() {
    fn assert_send_and_sync<T: Send + Sync>() {}

    assert_send_and_sync::<VulkanInstance>();
}

#[test]
fn instance_api_negotiation_rejects_vulkan10_and_caps_newer_loaders() {
    assert!(negotiate_instance_api_version(None).is_err());
    assert!(negotiate_instance_api_version(Some(vk::API_VERSION_1_0)).is_err());
    assert_eq!(
        negotiate_instance_api_version(Some(vk::API_VERSION_1_1)),
        Ok(vk::API_VERSION_1_1)
    );
    assert_eq!(
        negotiate_instance_api_version(Some(vk::API_VERSION_1_3)),
        Ok(vk::API_VERSION_1_2)
    );
}

#[test]
fn effective_device_api_is_bounded_by_instance_and_physical_versions() {
    assert_eq!(
        minimum_api_version(vk::API_VERSION_1_1, vk::API_VERSION_1_2),
        vk::API_VERSION_1_1
    );
    assert_eq!(
        minimum_api_version(vk::API_VERSION_1_2, vk::API_VERSION_1_1),
        vk::API_VERSION_1_1
    );
}

#[test]
fn platform_surface_extensions_are_availability_checked_and_need_khr_surface() {
    let available = [
        extension(ash::khr::surface::NAME),
        extension(ash::khr::xcb_surface::NAME),
        extension(ash::khr::wayland_surface::NAME),
    ];
    let platform = PlatformSurfaceExtensions::from_available(&available, true);
    assert_eq!(
        enabled_surface_extensions(true, platform),
        vec![
            ash::khr::surface::NAME,
            ash::khr::xcb_surface::NAME,
            ash::khr::wayland_surface::NAME,
        ]
    );
    assert!(enabled_surface_extensions(false, platform).is_empty());
    assert!(!PlatformSurfaceExtensions::from_available(&available, false).xcb);
}

#[test]
fn shared_instance_slot_retries_after_failure_and_caches_first_success() {
    let slot: SharedInstanceSlot<u32> = SharedInstanceSlot::new();
    let attempts = AtomicUsize::new(0);

    let first_error = slot
        .get_or_try_init(|| {
            attempts.fetch_add(1, Ordering::SeqCst);
            Err::<u32, _>("loader missing")
        })
        .unwrap_err();
    assert_eq!(first_error, "loader missing");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    let second_error = slot
        .get_or_try_init(|| {
            attempts.fetch_add(1, Ordering::SeqCst);
            Err::<u32, _>("no physical devices")
        })
        .unwrap_err();
    assert_eq!(second_error, "no physical devices");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);

    let first = slot
        .get_or_try_init(|| {
            attempts.fetch_add(1, Ordering::SeqCst);
            Ok::<u32, &str>(42)
        })
        .expect("subsequent creation succeeds after earlier failures");
    assert_eq!(*first, 42);
    assert_eq!(attempts.load(Ordering::SeqCst), 3);

    let second = slot
        .get_or_try_init(|| {
            attempts.fetch_add(1, Ordering::SeqCst);
            Err::<u32, _>("must not re-run after caching")
        })
        .expect("cached instance is reused without calling create again");
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
}

#[test]
fn shared_instance_slot_serializes_concurrent_initialization_to_one_instance() {
    let slot = Arc::new(SharedInstanceSlot::<usize>::new());
    let created = Arc::new(AtomicUsize::new(0));
    let workers = 8;
    let barrier = Arc::new(Barrier::new(workers));

    let handles: Vec<_> = (0..workers)
        .map(|_| {
            let slot = Arc::clone(&slot);
            let created = Arc::clone(&created);
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                slot.get_or_try_init(|| {
                    let count = created.fetch_add(1, Ordering::SeqCst) + 1;
                    Ok::<usize, ()>(count)
                })
                .expect("concurrent initialization succeeds")
            })
        })
        .collect();

    let results: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().expect("worker finished"))
        .collect();
    assert_eq!(created.load(Ordering::SeqCst), 1);
    for instance in &results[1..] {
        assert!(Arc::ptr_eq(&results[0], instance));
    }
}

#[test]
fn shared_instance_slot_recovers_after_panicking_initializer() {
    let slot: SharedInstanceSlot<u32> = SharedInstanceSlot::new();
    let panicked = catch_unwind(AssertUnwindSafe(|| {
        let _ = slot.get_or_try_init(|| -> Result<u32, ()> {
            panic!("simulated init panic");
        });
    }));
    assert!(panicked.is_err());

    let recovered = slot
        .get_or_try_init(|| Ok::<u32, ()>(7))
        .expect("slot retries cleanly after a panicked initializer");
    assert_eq!(*recovered, 7);
}
