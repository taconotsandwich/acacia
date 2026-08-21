use super::*;

#[test]
fn mouse_button_validation_requires_canonical_names() {
    assert!(canonical_mouse_button_name("LeftButton").is_ok());
    assert!(canonical_mouse_button_name("RightButton").is_ok());
    assert!(canonical_mouse_button_name("leftButton").is_err());
    assert!(canonical_mouse_button_name("Left").is_err());
}
