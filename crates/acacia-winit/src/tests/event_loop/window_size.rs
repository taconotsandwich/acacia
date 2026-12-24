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

#[test]
fn a_size_request_answered_at_once_is_a_resize_when_it_changes_the_window() {
    use winit::dpi::PhysicalSize;

    use super::super::windows::unreported_resize;

    let answer = Some(PhysicalSize::new(800, 600));

    assert_eq!(unreported_resize(Some([640, 480]), answer), answer);
    assert_eq!(unreported_resize(None, answer), answer);
    // The platform kept the window as it was: a tiled or maximized window.
    assert_eq!(unreported_resize(Some([800, 600]), answer), None);
    // The platform resizes later and reports it then.
    assert_eq!(unreported_resize(Some([640, 480]), None), None);
    assert_eq!(
        unreported_resize(Some([640, 480]), Some(PhysicalSize::new(0, 600))),
        None
    );
    assert_eq!(
        unreported_resize(Some([640, 480]), Some(PhysicalSize::new(800, 0))),
        None
    );
}
