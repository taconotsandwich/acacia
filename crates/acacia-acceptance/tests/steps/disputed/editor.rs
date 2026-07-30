disputed_given!(
    initial_editor_projection,
    "the reviewed Unix editor project and its initial model, selection, dirty-state, and history projection"
);
disputed_when_regex!(
    perform_editor_action,
    r"^(?:I perform exactly one editor-session action: <action>|I perform exactly one editor-session action: create Gameplay Root as a top-level 3D node|I perform exactly one editor-session action: select Camera|I perform exactly one editor-session action: rename Camera to Gameplay Camera|I perform exactly one editor-session action: disable Camera|I perform exactly one editor-session action: enable the authored disabled root)$",
    "I perform exactly one editor-session action: <action>"
);
disputed_then_regex!(
    editor_action_projection,
    r"^(?:the model, selection, dirty state, and history exactly match the reviewed <projection> projection|the model, selection, dirty state, and history exactly match the reviewed created Gameplay Root projection|the model, selection, dirty state, and history exactly match the reviewed selected Camera projection|the model, selection, dirty state, and history exactly match the reviewed renamed Gameplay Camera projection|the model, selection, dirty state, and history exactly match the reviewed disabled Camera projection|the model, selection, dirty state, and history exactly match the reviewed enabled authored root projection)$",
    "the model, selection, dirty state, and history exactly match the reviewed <projection> projection"
);
disputed_given!(
    completed_rename_transaction,
    "the reviewed Camera-to-History-Camera rename transaction has completed"
);
disputed_when!(
    undo_and_redo_transaction,
    "I undo and then redo that transaction"
);
disputed_then!(
    undo_redo_projection,
    "the recorded transition trace returns to the exact initial projection and then the exact renamed projection"
);
disputed_then!(
    transaction_identity,
    "undo and redo report the same nonempty transaction identity"
);
disputed_given!(
    dirty_renamed_editor_project,
    "the reviewed editor project has Camera renamed to Main Camera and is dirty"
);
disputed_when!(
    save_and_reopen_editor_project,
    "I save the world and reopen the project through the editor-session adapter"
);
disputed_then!(
    canonical_saved_world,
    "the saved world bytes exactly match the independently reviewed canonical bytes"
);
disputed_then!(
    reopened_editor_projection,
    "the reopened semantic projection exactly matches the reviewed Main Camera projection"
);
disputed_then!(reopened_editor_clean, "the reopened dirty state is clear");
disputed_given!(
    two_editor_project_copies,
    "two identical copies of the reviewed Unix editor project"
);
disputed_given!(
    editor_request_sequence,
    "the reviewed request sequence selects Camera, renames it to Main Camera, and enables the disabled root"
);
disputed_when!(
    direct_and_ndjson_routes,
    "I run the sequence once through direct editor control and once through one long-lived NDJSON child process"
);
disputed_then!(
    editor_response_sequence,
    "every response from each route exactly matches the reviewed response sequence"
);
disputed_then!(
    final_editor_projections,
    "each final project projection exactly matches the reviewed edited projection"
);
disputed_then!(
    editor_routes_match,
    "the two response sequences and final projections exactly match each other"
);
disputed_given!(
    editor_rollback_projection,
    "the reviewed world, selection, undo, redo, dirty-state, and disk projections"
);
disputed_when!(
    malformed_ndjson_rename,
    "I send a rename request for Camera without the required name through the NDJSON process"
);
disputed_then!(
    invalid_arguments_response,
    "the response is InvalidArguments and names the missing name argument"
);
disputed_then!(
    malformed_editor_state_unchanged,
    "the world, selection, undo, redo, dirty-state, and disk projections remain exactly unchanged"
);
