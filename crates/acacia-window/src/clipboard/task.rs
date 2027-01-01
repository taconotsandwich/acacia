//! Clipboard exchanges a script waits on.
//!
//! A script that asks for a window's clipboard is handed a [`Task`] it polls
//! wherever it likes, with no world at hand. The window's exchange keeps the
//! other half, a promise, beside the pending request, and settles it where
//! the request stops being pending: with the platform's answer, with
//! [`WindowError::ClipboardFocusLost`] when the window loses focus first, and
//! with [`WindowError::UnknownWindow`] when the window's frame goes with the
//! request still on it. The task itself ends the wait, with
//! [`WindowError::ClipboardUnavailable`], once [`ANSWER_TIMEOUT`] has passed
//! with none of these. So every task ends, whatever the host does with the
//! request.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use acacia_core::{Task, TaskHandle, WindowId};
use acacia_ecs::World;
use web_time::Instant;

use crate::writes::{CheckedWindowCommand, apply_window_command_queue};
use crate::{WindowClipboardOutcome, WindowCommand, WindowCommands, WindowError, WindowInputFrames, Windows};

/// How long a task waits for the platform's answer. The text of a read comes
/// from the application that copied it, which a Wayland compositor lets take
/// as long as it likes, and a host may serve no clipboard and say nothing. It
/// is time and not frames, since what is waited on does not run at the game's
/// frame rate, and it is longer than any clipboard limit a platform keeps
/// itself, so those answer first.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// How one exchange ended: the platform's answer, or why none came.
type Answer = Result<WindowClipboardOutcome, WindowError>;

/// Where an exchange leaves its answer for the task that waits on it.
#[derive(Debug, Default)]
struct AnswerSlot(Mutex<Option<Answer>>);

impl AnswerSlot {
    fn lock(&self) -> MutexGuard<'_, Option<Answer>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Leave `answer`, unless the exchange already ended another way.
    fn settle(&self, answer: Answer) {
        let mut settled = self.lock();
        if settled.is_none() {
            *settled = Some(answer);
        }
    }
}

/// The task's half of an exchange.
struct AwaitedAnswer {
    slot: Arc<AnswerSlot>,
    /// When the task stops waiting.
    deadline: Instant,
}

impl AwaitedAnswer {
    /// The slot as it stands at `now`, where a wait whose deadline has come
    /// with no answer ends as [`WindowError::ClipboardUnavailable`]. The
    /// deadline is judged only here, so an answer that arrived in a long frame
    /// is handed over however late the task is polled.
    fn slot_at(&self, now: Instant) -> MutexGuard<'_, Option<Answer>> {
        if now >= self.deadline {
            self.slot.settle(Err(WindowError::ClipboardUnavailable));
        }
        self.slot.lock()
    }
}

impl TaskHandle<WindowClipboardOutcome, WindowError> for AwaitedAnswer {
    fn is_done(&self) -> bool {
        self.slot_at(Instant::now()).is_some()
    }

    fn try_take(&mut self) -> Option<Answer> {
        self.slot_at(Instant::now()).take()
    }
}

/// The answer a window owes one task. Dropping the last copy with nothing
/// settled means nothing is left that could answer: the window's frame went,
/// or the frames did, so the task ends as its window being gone.
#[derive(Debug)]
struct OwedAnswer {
    window: WindowId,
    slot: Arc<AnswerSlot>,
}

impl Drop for OwedAnswer {
    fn drop(&mut self) {
        self.slot.settle(Err(WindowError::UnknownWindow(self.window)));
    }
}

/// The exchange's half of a script's clipboard task. A copy of the frames
/// that hold it shares the promise, so the task ends when any copy settles
/// it, or when the last one is dropped.
#[derive(Debug, Clone)]
pub(crate) struct WindowClipboardPromise(Arc<OwedAnswer>);

impl PartialEq for WindowClipboardPromise {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl WindowClipboardPromise {
    /// The promise of an answer to one exchange on `window`, and the task
    /// that waits on it.
    pub(crate) fn new(window: WindowId) -> (Self, Task<WindowClipboardOutcome, WindowError>) {
        let slot = Arc::new(AnswerSlot::default());
        let task = acacia_core::engine::task_from_handle(AwaitedAnswer {
            slot: slot.clone(),
            deadline: Instant::now() + ANSWER_TIMEOUT,
        });
        (Self(Arc::new(OwedAnswer { window, slot })), task)
    }

    /// End the task with `answer`. The first answer stands.
    pub(crate) fn settle(&self, answer: Answer) {
        self.0.slot.settle(answer);
    }
}

/// A window that [`check_clipboard_window`] found, for a script to ask a
/// clipboard exchange of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckedClipboardWindow(WindowId);

/// Check that `windows` has window `id`, whose clipboard a script asks for.
pub fn check_clipboard_window(windows: &Windows, id: WindowId) -> Result<CheckedClipboardWindow, WindowError> {
    if !windows.contains(id) {
        return Err(WindowError::UnknownWindow(id));
    }
    Ok(CheckedClipboardWindow(id))
}

/// Begin reading `window`'s clipboard as text. The request waits on the
/// window's input frame, and the command asks the platform for it once
/// queued with [`apply_window_command_queue`].
///
/// The task ends with the text, which is empty when the clipboard holds
/// none, with [`WindowError::ClipboardUnavailable`] when the platform
/// refuses, has no clipboard for the window or never answers, with
/// [`WindowError::ClipboardFocusLost`] when the window loses focus before the
/// answer, and with [`WindowError::UnknownWindow`] when it closes before it.
pub fn apply_read_clipboard_text(
    frames: &mut WindowInputFrames,
    window: CheckedClipboardWindow,
) -> (CheckedWindowCommand, Task<String, WindowError>) {
    let (request, task) = frames.begin_clipboard_task(window.0);
    let command = WindowCommand::ReadClipboardText { id: window.0, request };
    (CheckedWindowCommand(command), task.map(read_text))
}

/// Begin putting `text` on `window`'s clipboard, as
/// [`apply_read_clipboard_text`] begins a read. The task ends once the
/// platform has taken the text, or with the errors a read ends with.
pub fn apply_write_clipboard_text(
    frames: &mut WindowInputFrames,
    window: CheckedClipboardWindow,
    text: String,
) -> (CheckedWindowCommand, Task<(), WindowError>) {
    let (request, task) = frames.begin_clipboard_task(window.0);
    let command = WindowCommand::WriteClipboardText {
        id: window.0,
        request,
        text,
    };
    (CheckedWindowCommand(command), task.map(written))
}

/// Check, begin and queue a read of window `id`'s clipboard as text in
/// `world`. A world without a window list, input frames or a queue has no
/// backend to answer, and refuses it.
pub fn read_window_clipboard_text(world: &mut World, id: WindowId) -> Result<Task<String, WindowError>, WindowError> {
    let window = check_clipboard_world(world, id)?;
    let (command, task) = apply_read_clipboard_text(&mut world.resource_mut::<WindowInputFrames>(), window);
    apply_window_command_queue(&mut world.resource_mut::<WindowCommands>(), command);
    Ok(task)
}

/// Check, begin and queue a write of `text` to window `id`'s clipboard in
/// `world`, as [`read_window_clipboard_text`] does a read.
pub fn write_window_clipboard_text(
    world: &mut World,
    id: WindowId,
    text: String,
) -> Result<Task<(), WindowError>, WindowError> {
    let window = check_clipboard_world(world, id)?;
    let (command, task) = apply_write_clipboard_text(&mut world.resource_mut::<WindowInputFrames>(), window, text);
    apply_window_command_queue(&mut world.resource_mut::<WindowCommands>(), command);
    Ok(task)
}

/// Check that `world` has window `id` and the resources a clipboard exchange
/// goes through.
fn check_clipboard_world(world: &World, id: WindowId) -> Result<CheckedClipboardWindow, WindowError> {
    let window = {
        let windows = world
            .get_resource::<Windows>()
            .ok_or(WindowError::MissingResource("Windows"))?;
        check_clipboard_window(&windows, id)?
    };
    if world.get_resource::<WindowInputFrames>().is_none() {
        return Err(WindowError::MissingResource("WindowInputFrames"));
    }
    if world.get_resource::<WindowCommands>().is_none() {
        return Err(WindowError::MissingResource("WindowCommands"));
    }
    Ok(window)
}

/// What a read's answer hands a script: its text, or none for a clipboard
/// that holds no text.
fn read_text(outcome: WindowClipboardOutcome) -> Result<String, WindowError> {
    match outcome {
        WindowClipboardOutcome::Text(text) => Ok(text),
        WindowClipboardOutcome::Empty => Ok(String::new()),
        WindowClipboardOutcome::Written | WindowClipboardOutcome::Unavailable => Err(WindowError::ClipboardUnavailable),
    }
}

/// What a write's answer hands a script: nothing, once the platform has the
/// text.
fn written(outcome: WindowClipboardOutcome) -> Result<(), WindowError> {
    match outcome {
        WindowClipboardOutcome::Written => Ok(()),
        WindowClipboardOutcome::Text(_) | WindowClipboardOutcome::Empty | WindowClipboardOutcome::Unavailable => {
            Err(WindowError::ClipboardUnavailable)
        }
    }
}

#[cfg(test)]
#[path = "../tests/clipboard/task.rs"]
mod tests;
