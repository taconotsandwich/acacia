use super::*;

fn text_event(id: WindowId, event: WindowTextEvent) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::Text(event),
    }
}

fn committed(id: WindowId, value: &str) -> WindowEvent {
    text_event(id, WindowTextEvent::Committed(value.to_owned()))
}

fn clipboard_answer(
    id: WindowId,
    request: WindowClipboardRequestId,
    outcome: WindowClipboardOutcome,
) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::Clipboard(WindowClipboardResult { request, outcome }),
    }
}

#[test]
fn committed_text_stays_on_the_window_that_received_it() {
    let frames = frames_with(&[
        committed(PRIMARY_WINDOW_ID, "a"),
        committed(SECONDARY, "b"),
        committed(PRIMARY_WINDOW_ID, "c"),
    ]);

    let primary = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let secondary = frames.get(SECONDARY).expect("secondary frame");

    assert_eq!(primary.committed_text(), "ac");
    assert_eq!(secondary.committed_text(), "b");
    assert_eq!(primary.text_events().len(), 2);
    assert_eq!(secondary.text_events().len(), 1);
}

#[test]
fn each_window_composes_on_its_own() {
    let mut frames = frames_with(&[
        text_event(PRIMARY_WINDOW_ID, WindowTextEvent::CompositionStarted),
        text_event(
            PRIMARY_WINDOW_ID,
            WindowTextEvent::CompositionUpdated {
                text: "に".to_owned(),
                selection: Some((0, 3)),
            },
        ),
        committed(SECONDARY, "b"),
    ]);

    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .composition()
            .is_active()
    );
    assert!(
        !frames
            .get(SECONDARY)
            .expect("secondary frame")
            .composition()
            .is_active()
    );

    // The composition is retained state: a new frame drops the frame's events
    // but leaves the preedit standing.
    frames.begin_frame();
    let primary = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(primary.composition().preedit(), "に");
    assert_eq!(primary.composition().selection(), Some((0, 3)));
    assert!(primary.text_events().is_empty());
    assert_eq!(primary.committed_text(), "");
}

#[test]
fn a_clipboard_read_is_queued_for_its_window_and_waits_for_the_answer() {
    let mut frames = WindowInputFrames::default();
    let mut commands = WindowCommands::default();
    let request = frames.read_clipboard_text(SECONDARY, &mut commands);

    assert_eq!(
        commands.queue,
        vec![WindowCommand::ReadClipboardText {
            id: SECONDARY,
            request,
        }]
    );
    let frame = frames.get(SECONDARY).expect("secondary frame");
    assert!(frame.is_clipboard_pending(request));
    assert!(frame.clipboard_results().is_empty());

    frames.ingest(&clipboard_answer(
        SECONDARY,
        request,
        WindowClipboardOutcome::Text("copied".to_owned()),
    ));

    let frame = frames.get(SECONDARY).expect("secondary frame");
    assert!(!frame.is_clipboard_pending(request));
    assert_eq!(
        frame.clipboard_results()[0].text(),
        Some("copied"),
        "the answer belongs to the window that asked"
    );
}

#[test]
fn a_clipboard_write_carries_its_text_and_is_answered_like_a_read() {
    let mut frames = WindowInputFrames::default();
    let mut commands = WindowCommands::default();
    let request = frames.write_clipboard_text(PRIMARY_WINDOW_ID, &mut commands, "cut me");

    assert_eq!(
        commands.queue,
        vec![WindowCommand::WriteClipboardText {
            id: PRIMARY_WINDOW_ID,
            request,
            text: "cut me".to_owned(),
        }]
    );

    frames.ingest(&clipboard_answer(
        PRIMARY_WINDOW_ID,
        request,
        WindowClipboardOutcome::Written,
    ));

    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(
        frame.clipboard_results(),
        [WindowClipboardResult {
            request,
            outcome: WindowClipboardOutcome::Written,
        }]
    );
}

#[test]
fn clipboard_requests_are_unique_across_windows() {
    let mut frames = WindowInputFrames::default();
    let mut commands = WindowCommands::default();
    let primary = frames.read_clipboard_text(PRIMARY_WINDOW_ID, &mut commands);
    let secondary = frames.read_clipboard_text(SECONDARY, &mut commands);

    assert_ne!(primary, secondary);

    // The secondary window's answer never lands on the primary one.
    frames.ingest(&clipboard_answer(
        SECONDARY,
        secondary,
        WindowClipboardOutcome::Empty,
    ));

    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .is_clipboard_pending(primary)
    );
    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .clipboard_results()
            .is_empty()
    );
    assert_eq!(
        frames
            .get(SECONDARY)
            .expect("secondary frame")
            .clipboard_results()
            .len(),
        1
    );
}

#[test]
fn an_answer_to_a_request_nobody_made_never_materializes_a_frame() {
    let frames = frames_with(&[clipboard_answer(
        SECONDARY,
        WindowClipboardRequestId(9),
        WindowClipboardOutcome::Unavailable,
    )]);

    assert!(frames.is_empty());
}

#[test]
fn losing_focus_clears_composition_and_abandons_pending_clipboard_work() {
    let mut frames = WindowInputFrames::default();
    let mut commands = WindowCommands::default();
    let request = frames.read_clipboard_text(PRIMARY_WINDOW_ID, &mut commands);
    frames.ingest(&text_event(
        PRIMARY_WINDOW_ID,
        WindowTextEvent::CompositionStarted,
    ));
    frames.ingest(&text_event(
        PRIMARY_WINDOW_ID,
        WindowTextEvent::CompositionUpdated {
            text: "に".to_owned(),
            selection: None,
        },
    ));
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));

    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert!(frame.focus_lost());
    assert!(!frame.composition().is_active());
    assert_eq!(frame.composition().preedit(), "");
    assert_eq!(
        frame.text_events().last(),
        Some(&WindowTextEvent::CompositionEnded)
    );
    assert!(!frame.is_clipboard_pending(request));

    // The backend answers after focus left; the answer is dropped with the
    // request instead of landing in a window that has moved on.
    frames.ingest(&clipboard_answer(
        PRIMARY_WINDOW_ID,
        request,
        WindowClipboardOutcome::Text("stale".to_owned()),
    ));

    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .clipboard_results()
            .is_empty()
    );
}

#[test]
fn key_presses_say_how_much_text_arrived_before_them() {
    let mut frames = frames_with(&[
        committed(PRIMARY_WINDOW_ID, "a"),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", false),
        key(PRIMARY_WINDOW_ID, "Keyboard/ControlLeft", true),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyS", true),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyS", false),
        key(PRIMARY_WINDOW_ID, "Keyboard/ControlLeft", false),
        committed(PRIMARY_WINDOW_ID, "b"),
        committed(PRIMARY_WINDOW_ID, "c"),
        key(PRIMARY_WINDOW_ID, "Keyboard/Home", true),
    ]);
    let presses = |frames: &WindowInputFrames| -> Vec<(String, bool, usize)> {
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .key_presses()
            .iter()
            .map(|press| {
                (
                    press.control_path.clone(),
                    press.modifiers.control,
                    press.text_before,
                )
            })
            .collect()
    };

    // Every key that went down, in order, with the modifiers it went down
    // with; a release is not a press.
    assert_eq!(
        presses(&frames),
        vec![
            ("Keyboard/KeyA".to_owned(), false, 1),
            ("Keyboard/ControlLeft".to_owned(), true, 1),
            ("Keyboard/KeyS".to_owned(), true, 1),
            ("Keyboard/Home".to_owned(), false, 3),
        ]
    );
    frames.begin_frame();
    assert!(presses(&frames).is_empty(), "a new frame starts with none");
}

#[test]
fn key_presses_and_text_say_which_button_edges_came_before_them() {
    let mut frames = frames_with(&[
        committed(PRIMARY_WINDOW_ID, "a"),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, false),
        committed(PRIMARY_WINDOW_ID, "b"),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyB", true),
    ]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let presses: Vec<usize> = frame
        .key_presses()
        .iter()
        .map(|press| press.pointer_sequence)
        .collect();
    let edges: Vec<usize> = frame
        .pointer(WindowPointerId::MOUSE)
        .expect("mouse")
        .transitions()
        .iter()
        .map(|edge| edge.sequence)
        .collect();
    assert_eq!(edges, [0, 1]);
    assert_eq!(presses, [0, 2], "A came before both edges and B after them");
    assert_eq!(frame.text_pointer_sequences(), [0, 2]);
    frames.begin_frame();
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert!(frame.text_pointer_sequences().is_empty());
}
