//! Clipboard exchanges a script waits on.
//!
//! A script that asks for a window's clipboard is handed a [`Task`] it polls
//! wherever it likes, with no world at hand. The window's exchange keeps the
//! other half, a promise, beside the pending request, and settles it where
//! the request stops being pending: with the platform's answer, with
//! [`WindowError::ClipboardFocusLost`] when the window loses focus first,
//! with [`WindowError::ClipboardUnavailable`] when [`ANSWER_FRAMES`] frames
//! pass with no answer, and with [`WindowError::UnknownWindow`] when the
//! window's frame goes with the request still on it. So every task ends,
//! whatever the host does with the request.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_core::{Task, TaskHandle};
use acacia_ecs::World;

use crate::writes::{CheckedWindowCommand, apply_window_command_queue};
use crate::{WindowClipboardOutcome, WindowCommand, WindowCommands, WindowError, WindowId, WindowInputFrames, Windows};

/// How many frames a task waits for the platform's answer. A backend answers
/// in the frames after the request, or as soon as another application hands
/// the clipboard over; a host that has not answered by now serves no
/// clipboard, and the wait ends.
const ANSWER_FRAMES: u32 = 600;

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
struct AwaitedAnswer(Arc<AnswerSlot>);

impl TaskHandle<WindowClipboardOutcome, WindowError> for AwaitedAnswer {
    fn is_done(&self) -> bool {
        self.0.lock().is_some()
    }

    fn try_take(&mut self) -> Option<Answer> {
        self.0.lock().take()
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
pub(crate) struct WindowClipboardPromise {
    owed: Arc<OwedAnswer>,
    /// The frames the window may still begin before the task stops waiting.
    frames_left: u32,
}

impl PartialEq for WindowClipboardPromise {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.owed, &other.owed) && self.frames_left == other.frames_left
    }
}

impl WindowClipboardPromise {
    /// The promise of an answer to one exchange on `window`, and the task
    /// that waits on it.
    pub(crate) fn new(window: WindowId) -> (Self, Task<WindowClipboardOutcome, WindowError>) {
        let slot = Arc::new(AnswerSlot::default());
        let task = acacia_core::engine::task_from_handle(AwaitedAnswer(slot.clone()));
        let promise = Self {
            owed: Arc::new(OwedAnswer { window, slot }),
            frames_left: ANSWER_FRAMES,
        };
        (promise, task)
    }

    /// End the task with `answer`. The first answer stands.
    pub(crate) fn settle(&self, answer: Answer) {
        self.owed.slot.settle(answer);
    }

    /// Count a frame the window begins with the request unanswered. Returns
    /// whether the task still waits: once [`ANSWER_FRAMES`] frames have
    /// passed, it ends as [`WindowError::ClipboardUnavailable`].
    pub(crate) fn wait_a_frame(&mut self) -> bool {
        match self.frames_left.checked_sub(1) {
            Some(frames_left) => {
                self.frames_left = frames_left;
                true
            }
            None => {
                self.settle(Err(WindowError::ClipboardUnavailable));
                false
            }
        }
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
    let (command, task) = apply_read_clipboard_text(world.resource_mut::<WindowInputFrames>(), window);
    apply_window_command_queue(world.resource_mut::<WindowCommands>(), command);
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
    let (command, task) = apply_write_clipboard_text(world.resource_mut::<WindowInputFrames>(), window, text);
    apply_window_command_queue(world.resource_mut::<WindowCommands>(), command);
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
