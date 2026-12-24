use super::*;
use crate::{
    PRIMARY_WINDOW_ID, WindowClipboardRequestId, WindowClipboardResult, WindowDescriptor, WindowEvent, WindowEventKind,
    WindowState,
};

const GONE: WindowId = WindowId(9);

fn windows() -> Windows {
    Windows::from_primary(WindowState::default())
}

fn primary() -> CheckedClipboardWindow {
    check_clipboard_window(&windows(), PRIMARY_WINDOW_ID).expect("the primary window")
}

/// The request a clipboard command carries.
fn request_of(command: &CheckedWindowCommand) -> WindowClipboardRequestId {
    match &command.0 {
        WindowCommand::ReadClipboardText { request, .. } | WindowCommand::WriteClipboardText { request, .. } => {
            *request
        }
        other => panic!("not a clipboard command: {other:?}"),
    }
}

fn answer(window: WindowId, request: WindowClipboardRequestId, outcome: WindowClipboardOutcome) -> WindowEvent {
    WindowEvent {
        id: window,
        kind: WindowEventKind::Clipboard(WindowClipboardResult { request, outcome }),
    }
}

fn focus_lost(window: WindowId) -> WindowEvent {
    WindowEvent {
        id: window,
        kind: WindowEventKind::Focused(false),
    }
}

fn text(value: &str) -> WindowClipboardOutcome {
    WindowClipboardOutcome::Text(value.to_owned())
}

/// A read begun on the primary window, with its frames and its request.
fn begun_read() -> (WindowInputFrames, WindowClipboardRequestId, Task<String, WindowError>) {
    let mut frames = WindowInputFrames::default();
    let (command, task) = apply_read_clipboard_text(&mut frames, primary());
    (frames, request_of(&command), task)
}

/// A write begun on the primary window, with its frames and its request.
fn begun_write() -> (WindowInputFrames, WindowClipboardRequestId, Task<(), WindowError>) {
    let mut frames = WindowInputFrames::default();
    let (command, task) = apply_write_clipboard_text(&mut frames, primary(), "cut me".to_owned());
    (frames, request_of(&command), task)
}

/// What a read answered with `outcome` hands the script.
fn read_answered(outcome: WindowClipboardOutcome) -> Result<String, WindowError> {
    let (mut frames, request, task) = begun_read();
    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, outcome));
    task.try_take().ok().expect("an answered read is done")
}

/// What a write answered with `outcome` hands the script.
fn write_answered(outcome: WindowClipboardOutcome) -> Result<(), WindowError> {
    let (mut frames, request, task) = begun_write();
    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, outcome));
    task.try_take().ok().expect("an answered write is done")
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(windows());
    world.insert_resource(WindowInputFrames::default());
    world.insert_resource(WindowCommands::default());
    world
}

#[test]
fn only_a_window_the_game_has_can_be_asked_for_its_clipboard() {
    assert_eq!(
        check_clipboard_window(&windows(), GONE),
        Err(WindowError::UnknownWindow(GONE))
    );
    assert!(check_clipboard_window(&windows(), PRIMARY_WINDOW_ID).is_ok());
}

#[test]
fn a_read_asks_its_window_and_waits_on_its_frame() {
    let mut list = windows();
    let secondary = list.create(&WindowDescriptor::default());
    let window = check_clipboard_window(&list, secondary).expect("the secondary window");
    let mut frames = WindowInputFrames::default();

    let (command, task) = apply_read_clipboard_text(&mut frames, window);

    let request = request_of(&command);
    assert_eq!(command.id(), secondary);
    assert_eq!(command.0, WindowCommand::ReadClipboardText { id: secondary, request });
    assert!(frames.get(secondary).expect("its frame").is_clipboard_pending(request));
    assert!(frames.get(PRIMARY_WINDOW_ID).is_none());
    assert!(!task.is_done());
}

#[test]
fn a_write_carries_its_text_to_its_window() {
    let mut frames = WindowInputFrames::default();

    let (command, task) = apply_write_clipboard_text(&mut frames, primary(), "cut me".to_owned());

    let request = request_of(&command);
    assert_eq!(
        command.0,
        WindowCommand::WriteClipboardText {
            id: PRIMARY_WINDOW_ID,
            request,
            text: "cut me".to_owned(),
        }
    );
    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("its frame")
            .is_clipboard_pending(request)
    );
    assert!(!task.is_done());
}

#[test]
fn a_read_ends_with_the_text_in_the_frame_that_carries_the_answer() {
    let (mut frames, request, task) = begun_read();
    frames.begin_frame();
    assert!(!task.is_done());

    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, text("copied")));

    assert!(task.is_done());
    // The answer still reaches whoever reads the frame, as any answer does.
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("its frame");
    assert_eq!(frame.clipboard_results()[0].text(), Some("copied"));
    assert!(!frame.is_clipboard_pending(request));
    // The task outlives the frame its answer came in.
    frames.begin_frame();
    assert_eq!(task.try_take().ok(), Some(Ok("copied".to_owned())));
}

#[test]
fn a_clipboard_without_text_reads_as_no_text() {
    assert_eq!(read_answered(WindowClipboardOutcome::Empty), Ok(String::new()));
}

#[test]
fn a_read_the_platform_does_not_answer_with_text_is_unavailable() {
    assert_eq!(
        read_answered(WindowClipboardOutcome::Unavailable),
        Err(WindowError::ClipboardUnavailable)
    );
    assert_eq!(
        read_answered(WindowClipboardOutcome::Written),
        Err(WindowError::ClipboardUnavailable)
    );
}

#[test]
fn a_write_ends_once_the_platform_has_the_text() {
    assert_eq!(write_answered(WindowClipboardOutcome::Written), Ok(()));
}

#[test]
fn a_write_the_platform_does_not_take_is_unavailable() {
    for outcome in [
        WindowClipboardOutcome::Unavailable,
        WindowClipboardOutcome::Empty,
        text("not a write's answer"),
    ] {
        assert_eq!(
            write_answered(outcome.clone()),
            Err(WindowError::ClipboardUnavailable),
            "{outcome:?}"
        );
    }
}

#[test]
fn a_window_that_loses_focus_ends_its_tasks_without_an_answer() {
    let (mut frames, request, read) = begun_read();
    let (_, write) = apply_write_clipboard_text(&mut frames, primary(), "cut me".to_owned());

    frames.ingest(&focus_lost(PRIMARY_WINDOW_ID));

    assert!(read.is_done());
    assert!(write.is_done());
    // The answer that comes after focus left changes nothing.
    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, text("stale")));
    assert_eq!(read.try_take().ok(), Some(Err(WindowError::ClipboardFocusLost)));
    assert_eq!(write.try_take().ok(), Some(Err(WindowError::ClipboardFocusLost)));
}

#[test]
fn another_window_losing_focus_leaves_the_task_waiting() {
    let (mut frames, request, task) = begun_read();

    frames.ingest(&focus_lost(GONE));

    assert!(!task.is_done());
    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, text("copied")));
    assert_eq!(task.try_take().ok(), Some(Ok("copied".to_owned())));
}

#[test]
fn the_first_end_of_an_exchange_stands() {
    let (mut frames, request, task) = begun_read();
    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, text("copied")));

    frames.ingest(&focus_lost(PRIMARY_WINDOW_ID));
    drop(frames.remove(PRIMARY_WINDOW_ID));
    drop(frames);

    assert_eq!(task.try_take().ok(), Some(Ok("copied".to_owned())));
}

#[test]
fn a_task_nobody_answers_waits_its_frames_out_and_ends_as_unavailable() {
    let (mut frames, request, mut task) = begun_read();

    for frame in 0..ANSWER_FRAMES {
        frames.begin_frame();
        assert!(!task.is_done(), "frame {frame}");
        task = match task.try_take() {
            Err(task) => task,
            Ok(result) => panic!("nothing answered in frame {frame}, found {result:?}"),
        };
    }
    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("its frame")
            .is_clipboard_pending(request)
    );

    frames.begin_frame();

    assert!(task.is_done());
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("its frame");
    assert!(!frame.is_clipboard_pending(request));
    // The answer that comes after the wait ended is dropped with the request.
    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, text("late")));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("its frame");
    assert!(frame.clipboard_results().is_empty());
    assert_eq!(task.try_take().ok(), Some(Err(WindowError::ClipboardUnavailable)));
}

#[test]
fn an_answer_in_the_last_frame_of_the_wait_still_ends_the_task() {
    let (mut frames, request, task) = begun_write();
    for _ in 0..ANSWER_FRAMES {
        frames.begin_frame();
    }

    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, WindowClipboardOutcome::Written));
    frames.begin_frame();

    assert_eq!(task.try_take().ok(), Some(Ok(())));
}

#[test]
fn a_request_no_task_waits_on_stays_pending_however_long() {
    let mut frames = WindowInputFrames::default();
    let mut commands = WindowCommands::default();
    let request = frames.read_clipboard_text(PRIMARY_WINDOW_ID, &mut commands);

    for _ in 0..=ANSWER_FRAMES {
        frames.begin_frame();
    }

    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("its frame")
            .is_clipboard_pending(request)
    );
}

#[test]
fn a_window_that_closes_ends_the_tasks_nobody_answered() {
    let (mut frames, _, read) = begun_read();
    let (_, write) = apply_write_clipboard_text(&mut frames, primary(), "cut me".to_owned());

    drop(frames.remove(PRIMARY_WINDOW_ID));

    assert!(read.is_done());
    assert_eq!(
        read.try_take().ok(),
        Some(Err(WindowError::UnknownWindow(PRIMARY_WINDOW_ID)))
    );
    assert_eq!(
        write.try_take().ok(),
        Some(Err(WindowError::UnknownWindow(PRIMARY_WINDOW_ID)))
    );
}

#[test]
fn frames_that_go_end_the_tasks_nobody_answered() {
    let (frames, _, task) = begun_read();

    drop(frames);

    assert_eq!(
        task.try_take().ok(),
        Some(Err(WindowError::UnknownWindow(PRIMARY_WINDOW_ID)))
    );
}

#[test]
fn a_copy_of_the_frames_keeps_the_task_waiting_and_can_answer_it() {
    let (frames, request, task) = begun_read();
    let mut copy = frames.clone();
    assert_eq!(frames.get(PRIMARY_WINDOW_ID), copy.get(PRIMARY_WINDOW_ID));
    copy.begin_frame();
    assert_ne!(
        frames.get(PRIMARY_WINDOW_ID),
        copy.get(PRIMARY_WINDOW_ID),
        "the copy has waited a frame longer"
    );

    drop(frames);
    assert!(!task.is_done(), "the copy can still answer");

    copy.ingest(&answer(PRIMARY_WINDOW_ID, request, text("copied")));
    assert_eq!(task.try_take().ok(), Some(Ok("copied".to_owned())));
}

#[test]
fn frames_that_wait_for_different_tasks_differ() {
    let (first, ..) = begun_read();
    let (second, ..) = begun_read();

    assert_ne!(first.get(PRIMARY_WINDOW_ID), second.get(PRIMARY_WINDOW_ID));
}

#[test]
fn a_dropped_task_leaves_its_exchange_running() {
    let (mut frames, request, task) = begun_write();
    drop(task);

    frames.ingest(&answer(PRIMARY_WINDOW_ID, request, WindowClipboardOutcome::Written));

    let frame = frames.get(PRIMARY_WINDOW_ID).expect("its frame");
    assert_eq!(
        frame.clipboard_results(),
        [WindowClipboardResult {
            request,
            outcome: WindowClipboardOutcome::Written,
        }]
    );
}

#[test]
fn a_world_read_queues_the_command_and_ends_with_the_answer() {
    let mut world = world();

    let task = read_window_clipboard_text(&mut world, PRIMARY_WINDOW_ID).expect("a read begins");

    let queue = world.resource::<WindowCommands>().queue.clone();
    let [
        WindowCommand::ReadClipboardText {
            id: PRIMARY_WINDOW_ID,
            request,
        },
    ] = &queue[..]
    else {
        panic!("one read for the primary window, found {queue:?}");
    };
    assert!(!task.is_done());
    world
        .resource_mut::<WindowInputFrames>()
        .ingest(&answer(PRIMARY_WINDOW_ID, *request, text("copied")));
    assert_eq!(task.try_take().ok(), Some(Ok("copied".to_owned())));
}

#[test]
fn a_world_write_queues_the_command_and_ends_with_the_answer() {
    let mut world = world();

    let task = write_window_clipboard_text(&mut world, PRIMARY_WINDOW_ID, "cut me".to_owned()).expect("a write begins");

    let queue = world.resource::<WindowCommands>().queue.clone();
    let [
        WindowCommand::WriteClipboardText {
            id: PRIMARY_WINDOW_ID,
            request,
            text,
        },
    ] = &queue[..]
    else {
        panic!("one write for the primary window, found {queue:?}");
    };
    assert_eq!(text, "cut me");
    assert!(!task.is_done());
    world.resource_mut::<WindowInputFrames>().ingest(&answer(
        PRIMARY_WINDOW_ID,
        *request,
        WindowClipboardOutcome::Written,
    ));
    assert_eq!(task.try_take().ok(), Some(Ok(())));
}

#[test]
fn a_world_refuses_an_exchange_for_a_window_it_does_not_have() {
    let mut world = world();

    assert_eq!(
        read_window_clipboard_text(&mut world, GONE).err(),
        Some(WindowError::UnknownWindow(GONE))
    );
    assert_eq!(
        write_window_clipboard_text(&mut world, GONE, "cut me".to_owned()).err(),
        Some(WindowError::UnknownWindow(GONE))
    );
    assert!(world.resource::<WindowCommands>().queue.is_empty());
    assert!(world.resource::<WindowInputFrames>().is_empty());
}

#[test]
fn a_world_nothing_can_answer_in_refuses_an_exchange_and_begins_none() {
    let mut no_windows = World::new();
    no_windows.insert_resource(WindowInputFrames::default());
    no_windows.insert_resource(WindowCommands::default());
    assert_eq!(
        read_window_clipboard_text(&mut no_windows, PRIMARY_WINDOW_ID).err(),
        Some(WindowError::MissingResource("Windows"))
    );
    assert!(no_windows.resource::<WindowCommands>().queue.is_empty());
    assert!(no_windows.resource::<WindowInputFrames>().is_empty());

    let mut no_frames = World::new();
    no_frames.insert_resource(windows());
    no_frames.insert_resource(WindowCommands::default());
    assert_eq!(
        write_window_clipboard_text(&mut no_frames, PRIMARY_WINDOW_ID, "cut me".to_owned()).err(),
        Some(WindowError::MissingResource("WindowInputFrames"))
    );
    assert!(no_frames.resource::<WindowCommands>().queue.is_empty());

    let mut no_commands = World::new();
    no_commands.insert_resource(windows());
    no_commands.insert_resource(WindowInputFrames::default());
    assert_eq!(
        read_window_clipboard_text(&mut no_commands, PRIMARY_WINDOW_ID).err(),
        Some(WindowError::MissingResource("WindowCommands"))
    );
    assert!(no_commands.resource::<WindowInputFrames>().is_empty());
}

#[test]
fn the_clipboard_errors_say_what_happened() {
    assert_eq!(
        WindowError::ClipboardUnavailable.to_string(),
        "the clipboard is unavailable to the window"
    );
    assert_eq!(
        WindowError::ClipboardFocusLost.to_string(),
        "the window lost focus before the clipboard answered"
    );
}
