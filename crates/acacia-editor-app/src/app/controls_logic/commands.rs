use super::ActionSurface;

pub(super) fn wire_commands(surface: ActionSurface<'_>) {
    let bridge = surface.global::<crate::EditorBridge>();
    bridge.on_edit_commands(|state| {
        let commands = acacia_editor::presentation::commands::EditCommandState {
            playing: state.playing,
            text_focused: state.text_focused,
            can_undo: state.can_undo,
            can_redo: state.can_redo,
            undo_name: state.undo_name.to_string(),
            redo_name: state.redo_name.to_string(),
            has_selection: state.has_selection,
            can_rename: state.can_rename,
            selection_count: state.selection_count.max(0) as usize,
            graph_focused: state.graph_focused,
            graph_clipboard: state.graph_clipboard,
        }
        .commands();
        crate::EditCommands {
            undo: commands.undo,
            redo: commands.redo,
            undo_label: commands.undo_label.into(),
            redo_label: commands.redo_label.into(),
            copy: commands.copy,
            paste: commands.paste,
            duplicate: commands.duplicate,
            delete: commands.delete,
            rename: commands.rename,
            clear_selection: commands.clear_selection,
        }
    });
}
