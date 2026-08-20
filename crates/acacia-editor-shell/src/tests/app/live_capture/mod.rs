
use super::capture_size;

#[test]
fn explicit_capture_size_drives_hidden_surface_fallback() {
    assert_eq!(capture_size(Some(640), Some(360), (1280, 720)), (640, 360));
    assert_eq!(capture_size(Some(0), Some(5000), (1280, 720)), (1, 4096));
    assert_eq!(capture_size(Some(640), None, (1280, 720)), (1280, 720));
}
