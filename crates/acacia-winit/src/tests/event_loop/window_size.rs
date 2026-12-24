#[cfg(all(not(any(target_os = "ios", target_os = "android")), not(target_arch = "wasm32")))]
#[test]
fn a_native_window_opens_at_its_descriptors_size_in_physical_pixels() {
    use acacia_window::WindowDescriptor;
    use winit::dpi::{PhysicalSize, Size};

    let descriptor = WindowDescriptor {
        width: 1280,
        height: 720,
        ..WindowDescriptor::default()
    };

    let size = super::super::windows::opening_size(&descriptor);

    assert_eq!(size, Size::Physical(PhysicalSize::new(1280, 720)));
    // The scale of the monitor the window opens on does not grow it.
    assert_eq!(size.to_physical::<u32>(2.0), PhysicalSize::new(1280, 720));
}
