use crate::{PlayChild, PlayError, PlayModeBackend};

#[test]
fn editor_defers_child_selection_until_a_project_is_known() {
    let mut backend = PlayChild::new();
    assert!(!backend.is_active());
    assert!(!backend.scripts_loaded());
    backend.set_viewport_size(320, 200).unwrap();
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
    backend.exit().unwrap();
}
