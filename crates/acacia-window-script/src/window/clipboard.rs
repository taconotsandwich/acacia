//! A window's clipboard, as a script asks for it.

use acacia_core::Task;
use acacia_script_host::ctx::ScriptCtx;
use acacia_window::engine::{
    CheckedClipboardWindow, CheckedWindowCommand, apply_read_clipboard_text, apply_window_command_queue,
    apply_write_clipboard_text, check_clipboard_window,
};
use acacia_window::{WindowCommands, WindowError, WindowInputFrames, Windows};

use super::Window;

impl Window {
    /// Begin reading the window's clipboard as text, the twin of C#
    /// `ReadClipboardTextAsync`. The platform is asked after the frame, and
    /// the task is polled wherever the script likes, with no context.
    ///
    /// The task ends with the text, which is empty when the clipboard holds
    /// no text. It ends with [`WindowError::ClipboardUnavailable`] when the
    /// platform refuses, has no clipboard for the window or never answers,
    /// with [`WindowError::ClipboardFocusLost`] when the window loses focus
    /// before the answer, and with [`WindowError::UnknownWindow`] when the
    /// window closes before it. A request that is refused returns a task that
    /// is already done.
    ///
    /// A script that declares its access declares `Windows` to read, and
    /// `WindowInputFrames` and `WindowCommands` to write.
    pub fn read_clipboard_text_async(&self, ctx: &mut ScriptCtx<'_>) -> Task<String, WindowError> {
        self.begin_clipboard(ctx, apply_read_clipboard_text)
    }

    /// Begin putting `text` on the window's clipboard, the twin of C#
    /// `WriteClipboardTextAsync`. The task ends once the platform has taken
    /// the text, or with the errors [`Self::read_clipboard_text_async`] ends
    /// with. Dropping the task leaves the write running.
    pub fn write_clipboard_text_async(&self, ctx: &mut ScriptCtx<'_>, text: &str) -> Task<(), WindowError> {
        self.begin_clipboard(ctx, |frames, window| {
            apply_write_clipboard_text(frames, window, text.to_owned())
        })
    }

    /// Check the exchange and begin it, or return a task that is already done
    /// with why it was refused.
    fn begin_clipboard<T: Send + 'static, F>(&self, ctx: &mut ScriptCtx<'_>, begin: F) -> Task<T, WindowError>
    where
        F: FnOnce(&mut WindowInputFrames, CheckedClipboardWindow) -> (CheckedWindowCommand, Task<T, WindowError>),
    {
        self.check_clipboard(ctx)
            .and_then(|window| {
                let (command, task) = {
                    let mut frames = ctx
                        .resource_mut::<WindowInputFrames>()
                        .ok_or(WindowError::MissingResource("WindowInputFrames"))?;
                    begin(&mut frames, window)
                };
                queue_clipboard_command(ctx, command)?;
                Ok(task)
            })
            .unwrap_or_else(|error| Task::ready(Err(error)))
    }

    /// Check that the game has the window and the world what an exchange
    /// goes through, so a request never waits without its command.
    fn check_clipboard(&self, ctx: &ScriptCtx<'_>) -> Result<CheckedClipboardWindow, WindowError> {
        let window = {
            let windows = ctx
                .resource::<Windows>()
                .ok_or(WindowError::MissingResource("Windows"))?;
            check_clipboard_window(&windows, self.id)?
        };
        if ctx.resource::<WindowInputFrames>().is_none() {
            return Err(WindowError::MissingResource("WindowInputFrames"));
        }
        if ctx.resource::<WindowCommands>().is_none() {
            return Err(WindowError::MissingResource("WindowCommands"));
        }
        Ok(window)
    }
}

fn queue_clipboard_command(ctx: &mut ScriptCtx<'_>, command: CheckedWindowCommand) -> Result<(), WindowError> {
    let mut commands = ctx
        .resource_mut::<WindowCommands>()
        .ok_or(WindowError::MissingResource("WindowCommands"))?;
    apply_window_command_queue(&mut commands, command);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/window/clipboard.rs"]
mod tests;
