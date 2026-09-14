use super::*;
use crate::session::EditorSession;

#[test]
fn opening_reference_picker_resets_previous_search_and_folds() {
    let mut picker = ReferencePicker::default();
    picker.open("asset", "acacia.image.texture");
    picker.tree.filter = "wall".into();
    picker.tree.toggle("textures");
    picker.open("node", "");
    assert_eq!(picker.kind, "node");
    assert!(picker.asset_kind.is_empty());
    assert!(picker.tree.filter.is_empty());
    assert!(picker.tree.collapsed.is_empty());
}

#[test]
fn session_publishes_view_changes_without_creating_history() {
    let mut session = EditorSession::new();
    let before = session.snapshot();
    session.presentation_mut().hierarchy.toggle("parent");
    session.presentation_mut().hierarchy.filter = "camera".into();
    session.presentation_mut().profiler.select_frame(42);
    let snapshot = session.snapshot_handle().read().snapshot;
    assert!(snapshot.presentation.hierarchy.collapsed.contains("parent"));
    assert_eq!(snapshot.presentation.hierarchy.filter, "camera");
    assert_eq!(snapshot.presentation.profiler.selected, Some(42));
    assert!(!snapshot.presentation.profiler.follow_live);
    assert_eq!(snapshot.can_undo, before.can_undo);
    assert_eq!(snapshot.dirty_state, before.dirty_state);
}
