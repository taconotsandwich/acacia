/// The texts this world has asked its window to put on the clipboard.
fn clipboard_writes(world: &World) -> Vec<String> {
    world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            acacia_window::WindowCommand::WriteClipboardText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn copying_hands_the_selected_text_to_the_window() {
    let (mut world, entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    type_frame(&mut world, IN_FIELD, "abcdef");
    key_frame(&mut world, IN_FIELD, &[]);
    for _ in 0..2 {
        key_frame(&mut world, IN_FIELD, &["ShiftLeft", "ArrowLeft"]);
        key_frame(&mut world, IN_FIELD, &["ShiftLeft"]);
    }

    key_frame(&mut world, IN_FIELD, &[EDIT_ACCELERATOR, "KeyC"]);

    assert_eq!(
        clipboard_writes(&world),
        vec!["ef".to_owned()],
        "the window is handed what the field had selected"
    );
    assert_eq!(field_text(&world, entity, input), "abcdef");
    assert_eq!(
        canvas(&world, entity).selection().range(),
        4..6,
        "a copy leaves the selection where it found it"
    );
}

#[test]
fn pending_text_edits_drive_clipboard_selection_and_history_on_focused_field() {
    use acacia_ui_api::input_port::{UiInputPort, UiInputTextEditCommand};
    use acacia_window::{
        PRIMARY_WINDOW_ID, WindowClipboardOutcome, WindowClipboardResult, WindowCommand, WindowCommands, WindowEvent,
        WindowEventKind, WindowInputFrames,
    };

    let (mut world, entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    type_frame(&mut world, IN_FIELD, "hello");
    key_frame(&mut world, IN_FIELD, &[]);
    type_frame(&mut world, IN_FIELD, " there");
    key_frame(&mut world, IN_FIELD, &[]);
    assert_eq!(field_text(&world, entity, input), "hello there");

    {
        let port = world.resource_mut::<UiInputPort>();
        port.pending_text_edits
            .push((PRIMARY_WINDOW_ID.0, UiInputTextEditCommand::Undo));
    }
    ui_input_system(&mut world);
    // Typing that carries on from where the last character left the caret is
    // one run, so one step back takes back both chunks.
    assert_eq!(field_text(&world, entity, input), "");

    {
        let port = world.resource_mut::<UiInputPort>();
        port.pending_text_edits
            .push((PRIMARY_WINDOW_ID.0, UiInputTextEditCommand::Redo));
    }
    ui_input_system(&mut world);
    assert_eq!(field_text(&world, entity, input), "hello there");

    world.resource_mut::<WindowCommands>().queue.clear();
    {
        let port = world.resource_mut::<UiInputPort>();
        port.pending_text_edits
            .push((PRIMARY_WINDOW_ID.0, UiInputTextEditCommand::SelectAll));
        port.pending_text_edits
            .push((PRIMARY_WINDOW_ID.0, UiInputTextEditCommand::Copy));
    }
    ui_input_system(&mut world);
    assert_eq!(canvas(&world, entity).selection().range(), 0..11);
    assert_eq!(clipboard_writes(&world), vec!["hello there".to_owned()]);

    world.resource_mut::<WindowCommands>().queue.clear();
    {
        let port = world.resource_mut::<UiInputPort>();
        port.pending_text_edits
            .push((PRIMARY_WINDOW_ID.0, UiInputTextEditCommand::Cut));
    }
    ui_input_system(&mut world);
    assert_eq!(clipboard_writes(&world), vec!["hello there".to_owned()]);
    assert_eq!(field_text(&world, entity, input), "");

    world.resource_mut::<WindowCommands>().queue.clear();
    {
        let port = world.resource_mut::<UiInputPort>();
        port.pending_text_edits
            .push((PRIMARY_WINDOW_ID.0, UiInputTextEditCommand::Paste));
    }
    ui_input_system(&mut world);
    let request = world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .find_map(|command| match command {
            WindowCommand::ReadClipboardText { request, .. } => Some(*request),
            _ => None,
        })
        .expect("paste queues clipboard read");
    // The answer arrives inside the frame that reads it: starting a frame drops
    // the answers the one before it was handed.
    drive_window_pointer(&mut world, IN_FIELD, &[]);
    world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::Clipboard(WindowClipboardResult {
            request,
            outcome: WindowClipboardOutcome::Text("world".to_owned()),
        }),
    });
    interaction_frame(&mut world);
    assert_eq!(field_text(&world, entity, input), "world");
}
