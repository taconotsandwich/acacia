use super::*;

#[test]
fn editing_text_or_playing_reserves_destructive_shortcuts() {
    for (playing, text_focused) in [(true, false), (false, true)] {
        let commands = EditCommandState {
            playing,
            text_focused,
            can_undo: true,
            can_redo: true,
            has_selection: true,
            can_rename: true,
            selection_count: 1,
            graph_focused: true,
            graph_clipboard: true,
            ..Default::default()
        }
        .commands();
        assert!(!commands.undo && !commands.redo && !commands.copy && !commands.paste);
        assert!(
            !commands.duplicate
                && !commands.delete
                && !commands.rename
                && !commands.clear_selection
        );
    }
}

#[test]
fn graph_clipboard_and_single_rename_target_control_availability() {
    let mut state = EditCommandState {
        graph_clipboard: true,
        can_rename: true,
        selection_count: 2,
        ..Default::default()
    };
    assert!(!state.commands().paste);
    assert!(!state.commands().rename);
    state.graph_focused = true;
    assert!(state.commands().copy && state.commands().paste && state.commands().duplicate);
    state.selection_count = 1;
    assert!(state.commands().rename);
    state.undo_name = "Rename Camera".into();
    assert_eq!(state.commands().undo_label, "Undo Rename Camera");
    assert_eq!(state.commands().redo_label, "Redo");
}
