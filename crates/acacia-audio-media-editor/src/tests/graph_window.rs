//! What the window's buttons say when there is no editor to ask.

use super::set_selected_clip;

#[test]
fn setting_a_clip_with_no_editor_says_why_it_did_nothing() {
    assert_eq!(
        set_selected_clip("assets/hit.wav"),
        Err("The editor context is unavailable on this thread".to_owned())
    );
}
