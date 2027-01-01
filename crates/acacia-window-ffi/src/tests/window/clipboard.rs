use acacia_scripting_core::ffi::world_ptr::WorldScope;
use acacia_window::{WindowClipboardOutcome, WindowClipboardRequestId, WindowClipboardResult};

use super::*;

const MAIN: u64 = PRIMARY_WINDOW_ID.value();

/// A world a window backend serves: it lists the main window, keeps its
/// input frames and drains its commands.
fn clipboard_world() -> World {
    let mut world = setup_world();
    world.insert_resource(Windows::from_primary(WindowState::default()));
    world.insert_resource(WindowInputFrames::default());
    world
}

/// Take the queue as a backend does, and the request of the only clipboard
/// command in it.
fn drain(world: &mut World) -> (Vec<WindowCommand>, WindowClipboardRequestId) {
    let queue = std::mem::take(&mut world.resource_mut::<WindowCommands>().queue);
    let request = match &queue[..] {
        [WindowCommand::ReadClipboardText { request, .. }] | [WindowCommand::WriteClipboardText { request, .. }] => {
            *request
        }
        other => panic!("one clipboard command, found {other:?}"),
    };
    (queue, request)
}

fn ingest(world: &mut World, kind: WindowEventKind) {
    world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind,
    });
}

fn answer(world: &mut World, request: WindowClipboardRequestId, outcome: WindowClipboardOutcome) {
    ingest(
        world,
        WindowEventKind::Clipboard(WindowClipboardResult { request, outcome }),
    );
}

fn write(text: &[u8]) -> u64 {
    // SAFETY: `text` is readable for its length.
    unsafe { acacia_window_write_clipboard_text_async_by_id(MAIN, text.as_ptr(), text.len() as i32) }
}

/// Take into `buffer`, returning the status and the length the take wrote,
/// which stays `u32::MAX` when it wrote none.
fn take(handle: u64, buffer: &mut [u8]) -> (StatusCode, u32) {
    let mut written = u32::MAX;
    // SAFETY: `buffer` is writable for its length.
    let status = unsafe {
        acacia_window_clipboard_async_take(
            handle,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            Out::from(&mut written),
        )
    };
    (status, written)
}

/// Ask a take for the length alone, with no buffer.
fn take_length(handle: u64) -> (StatusCode, u32) {
    let mut written = u32::MAX;
    // SAFETY: a null buffer is a query.
    let status =
        unsafe { acacia_window_clipboard_async_take(handle, std::ptr::null_mut(), 0, Out::from(&mut written)) };
    (status, written)
}

/// Begin a read on the main window and answer it with `outcome`.
fn read_answered(scope: &mut WorldScope, outcome: WindowClipboardOutcome) -> u64 {
    let handle = acacia_window_read_clipboard_text_async_by_id(MAIN);
    assert_ne!(handle, 0);
    scope.with_mut(|world| {
        let (_, request) = drain(world);
        answer(world, request, outcome);
    });
    handle
}

fn assert_released(handle: u64) {
    assert_eq!(acacia_window_clipboard_async_is_complete(handle), FFI_ERROR_BOOL);
    assert_eq!(peek_last_error(), "invalid window clipboard operation handle");
    assert_eq!(take_length(handle), (StatusCode::InvalidHandle, u32::MAX));
    assert_eq!(acacia_window_clipboard_async_dispose(handle), StatusCode::InvalidHandle);
    assert_eq!(peek_last_error(), "invalid window clipboard operation handle");
}

#[test]
fn a_read_waits_for_the_platform_and_hands_back_its_text() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        let handle = acacia_window_read_clipboard_text_async_by_id(MAIN);
        assert_ne!(handle, 0);
        assert_eq!(acacia_window_clipboard_async_is_complete(handle), 0);
        assert_eq!(take_length(handle), (StatusCode::InvalidArgument, u32::MAX));
        assert_eq!(peek_last_error(), "window clipboard operation is still pending");

        let request = scope.with_mut(|world| {
            let (queue, request) = drain(world);
            assert_eq!(
                queue,
                vec![WindowCommand::ReadClipboardText {
                    id: PRIMARY_WINDOW_ID,
                    request,
                }]
            );
            request
        });
        // A pending take kept the handle.
        assert_eq!(acacia_window_clipboard_async_is_complete(handle), 0);

        let text = "copied \u{e9}";
        scope.with_mut(|world| answer(world, request, WindowClipboardOutcome::Text(text.to_owned())));
        assert_eq!(acacia_window_clipboard_async_is_complete(handle), 1);

        // A take without room for the text reports its length and keeps it.
        assert_eq!(take_length(handle), (StatusCode::Ok, text.len() as u32));
        let mut small = [0xAA_u8; 4];
        assert_eq!(take(handle, &mut small), (StatusCode::Ok, text.len() as u32));
        assert_eq!(small, [0xAA; 4]);
        assert_eq!(acacia_window_clipboard_async_is_complete(handle), 1);

        let mut buffer = vec![0_u8; text.len()];
        assert_eq!(take(handle, &mut buffer), (StatusCode::Ok, text.len() as u32));
        assert_eq!(buffer, text.as_bytes());
        assert_released(handle);
    })
    .expect("no world is bound");
}

#[test]
fn a_write_hands_the_platform_its_text_and_ends_with_none() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        let handle = write(b"cut me");
        assert_ne!(handle, 0);
        assert_eq!(acacia_window_clipboard_async_is_complete(handle), 0);

        scope.with_mut(|world| {
            let (queue, request) = drain(world);
            assert_eq!(
                queue,
                vec![WindowCommand::WriteClipboardText {
                    id: PRIMARY_WINDOW_ID,
                    request,
                    text: "cut me".to_owned(),
                }]
            );
            answer(world, request, WindowClipboardOutcome::Written);
        });

        assert_eq!(acacia_window_clipboard_async_is_complete(handle), 1);
        assert_eq!(take_length(handle), (StatusCode::Ok, 0));
        assert_released(handle);
    })
    .expect("no world is bound");
}

#[test]
fn a_clipboard_without_text_reads_as_no_text() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        let handle = read_answered(scope, WindowClipboardOutcome::Empty);

        assert_eq!(take_length(handle), (StatusCode::Ok, 0));
        assert_released(handle);
    })
    .expect("no world is bound");
}

#[test]
fn an_exchange_that_fails_says_why_and_releases_its_handle() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        let refused = read_answered(scope, WindowClipboardOutcome::Unavailable);
        assert_eq!(acacia_window_clipboard_async_is_complete(refused), 1);
        assert_eq!(take_length(refused), (StatusCode::NotReady, u32::MAX));
        assert_eq!(peek_last_error(), "the clipboard is unavailable to the window");
        assert_released(refused);

        let unfocused = write(b"cut me");
        scope.with_mut(|world| {
            drain(world);
            ingest(world, WindowEventKind::Focused(false));
        });
        assert_eq!(acacia_window_clipboard_async_is_complete(unfocused), 1);
        assert_eq!(take_length(unfocused), (StatusCode::NotReady, u32::MAX));
        assert_eq!(peek_last_error(), "the window lost focus before the clipboard answered");
        assert_released(unfocused);

        let closed = acacia_window_read_clipboard_text_async_by_id(MAIN);
        scope.with_mut(|world| {
            drain(world);
            drop(world.resource_mut::<WindowInputFrames>().remove(PRIMARY_WINDOW_ID));
        });
        assert_eq!(acacia_window_clipboard_async_is_complete(closed), 1);
        assert_eq!(take_length(closed), (StatusCode::InvalidHandle, u32::MAX));
        assert_eq!(peek_last_error(), "window id not found");
        assert_released(closed);
    })
    .expect("no world is bound");
}

#[test]
fn a_disposed_exchange_still_runs_without_its_handle() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        let handle = write(b"cut me");
        assert_eq!(acacia_window_clipboard_async_dispose(handle), StatusCode::Ok);
        assert_released(handle);

        scope.with_mut(|world| {
            let (queue, request) = drain(world);
            assert_eq!(queue.len(), 1, "the write still reaches the platform");
            answer(world, request, WindowClipboardOutcome::Written);
            let frames = world.resource::<WindowInputFrames>();
            let frame = frames.get(PRIMARY_WINDOW_ID).expect("the main window's frame");
            assert!(!frame.is_clipboard_pending(request));
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_released_handle_stays_refused_after_a_new_exchange_has_begun() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        let taken = read_answered(scope, WindowClipboardOutcome::Empty);
        let disposed = write(b"cut me");
        scope.with_mut(drain);
        assert_eq!(take_length(taken), (StatusCode::Ok, 0));
        assert_eq!(acacia_window_clipboard_async_dispose(disposed), StatusCode::Ok);

        let begun = [acacia_window_read_clipboard_text_async_by_id(MAIN), write(b"copied")];
        for released in [taken, disposed] {
            assert!(!begun.contains(&released));
            assert_released(released);
        }

        // The refused calls left the new exchanges waiting.
        for handle in begun {
            assert_eq!(acacia_window_clipboard_async_is_complete(handle), 0);
            assert_eq!(acacia_window_clipboard_async_dispose(handle), StatusCode::Ok);
        }
    })
    .expect("no world is bound");
}

#[test]
fn an_exchange_that_cannot_begin_returns_no_handle_and_queues_nothing() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_window_read_clipboard_text_async_by_id(999), 0);
        assert_eq!(peek_last_error(), "window id not found");
        assert_eq!(
            // SAFETY: `b"cut"` spans the length passed with it.
            unsafe { acacia_window_write_clipboard_text_async_by_id(999, b"cut".as_ptr(), 3) },
            0
        );
        assert_eq!(peek_last_error(), "window id not found");

        assert_eq!(
            // SAFETY: the null text is rejected before it is read.
            unsafe { acacia_window_write_clipboard_text_async_by_id(MAIN, std::ptr::null(), 4) },
            0
        );
        assert_eq!(peek_last_error(), "ptr: null pointer with length 4");
        assert_eq!(
            // SAFETY: the negative length is rejected before the text is read.
            unsafe { acacia_window_write_clipboard_text_async_by_id(MAIN, b"cut".as_ptr(), -1) },
            0
        );
        assert_eq!(peek_last_error(), "ptr: negative length -1");
        assert_eq!(write(&[0xFF, 0xFE]), 0);
        assert!(peek_last_error().starts_with("ptr: "), "{}", peek_last_error());

        scope.with_mut(|world| {
            assert!(world.resource::<WindowCommands>().queue.is_empty());
            assert!(world.resource::<WindowInputFrames>().is_empty());
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_world_no_backend_serves_begins_no_exchange() {
    // The world the window exports otherwise fill in: no frames, so nothing
    // would ever answer.
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_window_read_clipboard_text_async_by_id(MAIN), 0);
        assert_eq!(peek_last_error(), "the world has no Windows, which windows need");

        scope.with_mut(|world| world.insert_resource(Windows::from_primary(WindowState::default())));
        assert_eq!(write(b"cut me"), 0);
        assert_eq!(
            peek_last_error(),
            "the world has no WindowInputFrames, which windows need"
        );
        scope.with_mut(|world| assert!(world.resource::<WindowCommands>().queue.is_empty()));
    })
    .expect("no world is bound");

    assert_eq!(acacia_window_read_clipboard_text_async_by_id(MAIN), 0);
    assert_eq!(peek_last_error(), "no world pointer set");
    assert_eq!(write(b"cut me"), 0);
    assert_eq!(peek_last_error(), "no world pointer set");
}

#[test]
fn a_take_names_its_rejected_arguments() {
    let mut world = clipboard_world();
    enter_world(&mut world, |scope| {
        let handle = read_answered(scope, WindowClipboardOutcome::Text("copied".to_owned()));
        let mut buffer = [0_u8; 6];

        // SAFETY: the buffer is writable for its length.
        let status = unsafe { acacia_window_clipboard_async_take(handle, buffer.as_mut_ptr(), 6, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_written: null pointer");

        // The refused take left the exchange to be taken.
        assert_eq!(take(handle, &mut buffer), (StatusCode::Ok, 6));
        assert_eq!(&buffer, b"copied");
    })
    .expect("no world is bound");
}

#[test]
fn the_clipboard_errors_have_their_statuses() {
    assert_eq!(
        window_error_status(&WindowError::ClipboardUnavailable),
        StatusCode::NotReady
    );
    assert_eq!(
        window_error_status(&WindowError::ClipboardFocusLost),
        StatusCode::NotReady
    );
}
