use super::*;

#[test]
fn native_and_dom_command_keys_keep_their_normalized_control_names() {
    for (key, dom, control) in [
        (KeyCode::SuperLeft, "MetaLeft", "LeftSuper"),
        (KeyCode::SuperRight, "MetaRight", "RightSuper"),
    ] {
        assert_eq!(keycode_to_control_name(key), control);
        assert!(KEYBOARD_CONTROLS
            .iter()
            .any(|&(native, browser, name)| native == key && browser == dom && name == control));
        assert!(keyboard_controls()
            .iter()
            .any(|candidate| candidate.name == control));
    }
}
