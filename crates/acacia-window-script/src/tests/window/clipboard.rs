use acacia_core::WindowId;
use acacia_ecs::Entity;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_window::{
    WindowClipboardOutcome, WindowClipboardRequestId, WindowClipboardResult, WindowCommand, WindowDescriptor,
    WindowEvent, WindowEventKind, WindowState,
};

use super::*;

const GONE: WindowId = acacia_core::engine::window_id_from_raw(9);

/// What a world with a window backend holds for a clipboard exchange.
#[derive(Clone, Copy)]
struct Resources {
    windows: bool,
    frames: bool,
    commands: bool,
}

const EVERY_RESOURCE: Resources = Resources {
    windows: true,
    frames: true,
    commands: true,
};

fn harness_with(resources: Resources) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    if resources.windows {
        harness.insert_resource(Windows::from_primary(WindowState::default()));
    }
    if resources.frames {
        harness.insert_resource(WindowInputFrames::default());
    }
    if resources.commands {
        harness.insert_resource(WindowCommands::default());
    }
    let node = harness.spawn();
    (harness, node)
}

fn harness() -> (ScriptHarness, Entity) {
    harness_with(EVERY_RESOURCE)
}

fn queued(ctx: &ScriptCtx<'_>) -> Vec<WindowCommand> {
    ctx.resource::<WindowCommands>().unwrap().queue.clone()
}

/// The request of the only command queued, which must be a clipboard one.
fn only_request(ctx: &ScriptCtx<'_>) -> WindowClipboardRequestId {
    match &queued(ctx)[..] {
        [WindowCommand::ReadClipboardText { request, .. }] | [WindowCommand::WriteClipboardText { request, .. }] => {
            *request
        }
        other => panic!("one clipboard command, found {other:?}"),
    }
}

fn is_pending(ctx: &ScriptCtx<'_>, window: WindowId, request: WindowClipboardRequestId) -> bool {
    ctx.resource::<WindowInputFrames>()
        .unwrap()
        .get(window)
        .is_some_and(|frame| frame.is_clipboard_pending(request))
}

fn ingest(ctx: &mut ScriptCtx<'_>, window: WindowId, kind: WindowEventKind) {
    ctx.resource_mut::<WindowInputFrames>()
        .unwrap()
        .ingest(&WindowEvent { id: window, kind });
}

fn answer(
    ctx: &mut ScriptCtx<'_>,
    window: WindowId,
    request: WindowClipboardRequestId,
    outcome: WindowClipboardOutcome,
) {
    ingest(
        ctx,
        window,
        WindowEventKind::Clipboard(WindowClipboardResult { request, outcome }),
    );
}

#[test]
fn a_read_asks_the_platform_and_ends_with_the_text_it_answers() {
    let (mut harness, node) = harness();

    let task = harness.ctx(node, |ctx| {
        let main = Window::main();
        let task = main.read_clipboard_text_async(ctx);

        let request = only_request(ctx);
        assert_eq!(
            queued(ctx),
            vec![WindowCommand::ReadClipboardText {
                id: WindowId::PRIMARY,
                request,
            }]
        );
        assert!(is_pending(ctx, WindowId::PRIMARY, request));
        assert!(!task.is_done());

        answer(
            ctx,
            WindowId::PRIMARY,
            request,
            WindowClipboardOutcome::Text("copied".to_owned()),
        );
        task
    });

    // The task is polled with no context at hand.
    assert!(task.is_done());
    assert_eq!(task.try_take().ok(), Some(Ok("copied".to_owned())));
}

#[test]
fn a_write_hands_the_platform_its_text_and_ends_once_it_is_taken() {
    let (mut harness, node) = harness();

    let task = harness.ctx(node, |ctx| {
        let main = Window::main();
        let task = main.write_clipboard_text_async(ctx, "cut me");

        let request = only_request(ctx);
        assert_eq!(
            queued(ctx),
            vec![WindowCommand::WriteClipboardText {
                id: WindowId::PRIMARY,
                request,
                text: "cut me".to_owned(),
            }]
        );
        assert!(is_pending(ctx, WindowId::PRIMARY, request));
        assert!(!task.is_done());

        answer(ctx, WindowId::PRIMARY, request, WindowClipboardOutcome::Written);
        task
    });

    assert_eq!(task.try_take().ok(), Some(Ok(())));
}

#[test]
fn an_exchange_goes_to_the_window_that_asked() {
    let (mut harness, node) = harness();

    harness.ctx(node, |ctx| {
        let id = ctx
            .resource_mut::<Windows>()
            .unwrap()
            .create(&WindowDescriptor::default());
        let other = Window::try_get(ctx, id).unwrap();

        let task = other.read_clipboard_text_async(ctx);

        let request = only_request(ctx);
        assert_eq!(
            queued(ctx),
            vec![WindowCommand::ReadClipboardText {
                id: other.id(),
                request,
            }]
        );
        assert!(is_pending(ctx, other.id(), request));
        assert!(!is_pending(ctx, WindowId::PRIMARY, request));

        answer(ctx, other.id(), request, WindowClipboardOutcome::Empty);
        assert_eq!(task.try_take().ok(), Some(Ok(String::new())));
    });
}

#[test]
fn a_platform_that_refuses_ends_the_task_as_unavailable() {
    let (mut harness, node) = harness();

    harness.ctx(node, |ctx| {
        let main = Window::main();
        let read = main.read_clipboard_text_async(ctx);
        let request = only_request(ctx);
        answer(ctx, WindowId::PRIMARY, request, WindowClipboardOutcome::Unavailable);
        assert_eq!(read.try_take().ok(), Some(Err(WindowError::ClipboardUnavailable)));

        ctx.resource_mut::<WindowCommands>().unwrap().queue.clear();
        let write = main.write_clipboard_text_async(ctx, "cut me");
        let request = only_request(ctx);
        answer(ctx, WindowId::PRIMARY, request, WindowClipboardOutcome::Unavailable);
        assert_eq!(write.try_take().ok(), Some(Err(WindowError::ClipboardUnavailable)));
    });
}

#[test]
fn a_window_that_loses_focus_ends_the_task_without_an_answer() {
    let (mut harness, node) = harness();

    harness.ctx(node, |ctx| {
        let main = Window::main();
        let read = main.read_clipboard_text_async(ctx);
        let write = main.write_clipboard_text_async(ctx, "cut me");

        ingest(ctx, WindowId::PRIMARY, WindowEventKind::Focused(false));

        assert_eq!(read.try_take().ok(), Some(Err(WindowError::ClipboardFocusLost)));
        assert_eq!(write.try_take().ok(), Some(Err(WindowError::ClipboardFocusLost)));
    });
}

#[test]
fn a_window_the_game_no_longer_has_begins_no_exchange() {
    let (mut harness, node) = harness();

    harness.ctx(node, |ctx| {
        let gone = Window { id: GONE };

        assert_eq!(
            gone.read_clipboard_text_async(ctx).try_take().ok(),
            Some(Err(WindowError::UnknownWindow(GONE)))
        );
        assert_eq!(
            gone.write_clipboard_text_async(ctx, "cut me").try_take().ok(),
            Some(Err(WindowError::UnknownWindow(GONE)))
        );
        assert!(queued(ctx).is_empty());
        assert!(ctx.resource::<WindowInputFrames>().unwrap().is_empty());
    });
}

#[test]
fn a_world_without_a_window_backend_begins_no_exchange() {
    let missing = [
        (
            Resources {
                windows: false,
                ..EVERY_RESOURCE
            },
            "Windows",
        ),
        (
            Resources {
                frames: false,
                ..EVERY_RESOURCE
            },
            "WindowInputFrames",
        ),
        (
            Resources {
                commands: false,
                ..EVERY_RESOURCE
            },
            "WindowCommands",
        ),
    ];
    for (resources, name) in missing {
        let (mut harness, node) = harness_with(resources);
        harness.ctx(node, |ctx| {
            let main = Window::main();

            assert_eq!(
                main.read_clipboard_text_async(ctx).try_take().ok(),
                Some(Err(WindowError::MissingResource(name)))
            );
            assert_eq!(
                main.write_clipboard_text_async(ctx, "cut me").try_take().ok(),
                Some(Err(WindowError::MissingResource(name)))
            );
            // Nothing is left waiting for a command that was never queued.
            if let Some(commands) = ctx.resource::<WindowCommands>() {
                assert!(commands.queue.is_empty(), "{name}");
            }
            if let Some(frames) = ctx.resource::<WindowInputFrames>() {
                assert!(frames.is_empty(), "{name}");
            }
        });
    }
}
