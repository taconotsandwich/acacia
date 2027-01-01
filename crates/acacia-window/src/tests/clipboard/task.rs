use super::*;
use crate::{
    PRIMARY_WINDOW_ID, WindowClipboardRequestId, WindowClipboardResult, WindowDescriptor, WindowEvent, WindowEventKind,
    WindowState,
};

const GONE: WindowId = acacia_core::engine::window_id_from_raw(9);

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

/// The task's half of an exchange that stops waiting at `deadline`, and the
/// promise that can still answer it.
fn waiting_until(deadline: Instant) -> (WindowClipboardPromise, AwaitedAnswer) {
    let slot = Arc::new(AnswerSlot::default());
    let owed = OwedAnswer {
        window: PRIMARY_WINDOW_ID,
        slot: slot.clone(),
    };
    (WindowClipboardPromise(Arc::new(owed)), AwaitedAnswer { slot, deadline })
}

#[test]
fn a_wait_nobody_answers_ends_as_unavailable_at_its_deadline() {
    let deadline = Instant::now() + ANSWER_TIMEOUT;
    let (promise, waiting) = waiting_until(deadline);

    assert_eq!(*waiting.slot_at(deadline - Duration::from_nanos(1)), None);
    assert_eq!(*waiting.slot_at(deadline), Some(Err(WindowError::ClipboardUnavailable)));

    // The answer that comes after the wait ended changes nothing.
    promise.settle(Ok(text("late")));
    assert_eq!(*waiting.slot_at(deadline), Some(Err(WindowError::ClipboardUnavailable)));
}

#[test]
fn an_answer_that_came_is_handed_over_however_late_the_task_is_polled() {
    let deadline = Instant::now() + ANSWER_TIMEOUT;
    let (promise, waiting) = waiting_until(deadline);
    promise.settle(Ok(text("copied")));

    assert_eq!(*waiting.slot_at(deadline + ANSWER_TIMEOUT), Some(Ok(text("copied"))));
}

#[test]
fn a_poll_judges_the_deadline_by_the_clock() {
    let (_promise, waiting) = waiting_until(Instant::now());
    assert!(waiting.is_done());

    let (_promise, mut waiting) = waiting_until(Instant::now());
    assert_eq!(waiting.try_take(), Some(Err(WindowError::ClipboardUnavailable)));

    let (_promise, mut waiting) = waiting_until(Instant::now() + ANSWER_TIMEOUT);
    assert!(!waiting.is_done());
    assert_eq!(waiting.try_take(), None);
}

#[test]
fn frames_that_pass_do_not_end_a_wait() {
    let (mut frames, request, task) = begun_read();

    for _ in 0..1000 {
        frames.begin_frame();
    }

    assert!(!task.is_done());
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
