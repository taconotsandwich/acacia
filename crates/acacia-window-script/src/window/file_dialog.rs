//! Native open and save file dialogs on a window, as a script asks for them.

use acacia_core::Task;
use acacia_script_host::ctx::ScriptCtx;
use acacia_window::engine::{
    CheckedFileDialogRequest, apply_open_file_dialog, apply_save_file_dialog, check_file_dialog_options,
    check_file_dialog_request,
};
use acacia_window::{FileDialogOptions, WindowError, WindowFileDialogMode, WindowFileDialogs, Windows};

use super::Window;

impl Window {
    /// Open a native file-selection dialog parented to this window, the twin
    /// of C# `OpenFileDialogAsync`.
    ///
    /// Returns a [`Task`] that resolves to `Some(paths)` when the user picks
    /// one or more files, `None` when the user dismisses the dialog, or an
    /// error if the window closes while the dialog is open or a selected path
    /// is not valid UTF-8.
    ///
    /// Each filter extension in `options.filters` must be given without its
    /// leading dot (for example `"png"`); `"*"` alone matches every file.
    /// Only one file dialog (open, save, or UI file input) may be open per
    /// window at a time. A request that is refused, as a second one is with
    /// [`WindowError::FileDialogBusy`], returns a task that is already done.
    ///
    /// A script that declares its access declares `Windows` to read and
    /// `WindowFileDialogs` to write.
    pub fn open_file_dialog_async(
        &self,
        ctx: &mut ScriptCtx<'_>,
        options: &FileDialogOptions,
    ) -> Task<Option<Vec<String>>, WindowError> {
        self.begin_file_dialog(ctx, WindowFileDialogMode::Open, options, apply_open_file_dialog)
    }

    /// Open a native save-file dialog parented to this window, the twin of C#
    /// `SaveFileDialogAsync`.
    ///
    /// Returns a [`Task`] that resolves to `Some(path)` when the user picks a
    /// destination, `None` when the user dismisses the dialog, or an error if
    /// the window closes while the dialog is open or the selected path is not
    /// valid UTF-8.
    ///
    /// Each filter extension in `options.filters` must be given without its
    /// leading dot (for example `"sav"`); `"*"` alone matches every file.
    /// Only one file dialog (open, save, or UI file input) may be open per
    /// window at a time. A request that is refused, as a second one is with
    /// [`WindowError::FileDialogBusy`], returns a task that is already done.
    ///
    /// A script that declares its access declares `Windows` to read and
    /// `WindowFileDialogs` to write.
    pub fn save_file_dialog_async(
        &self,
        ctx: &mut ScriptCtx<'_>,
        options: &FileDialogOptions,
    ) -> Task<Option<String>, WindowError> {
        self.begin_file_dialog(ctx, WindowFileDialogMode::Save, options, apply_save_file_dialog)
    }

    /// Check the request and begin it, or return a task that is already done
    /// with why it was refused.
    fn begin_file_dialog<T: Send + 'static, F>(
        &self,
        ctx: &mut ScriptCtx<'_>,
        mode: WindowFileDialogMode,
        options: &FileDialogOptions,
        begin: F,
    ) -> Task<T, WindowError>
    where
        F: FnOnce(&mut WindowFileDialogs, CheckedFileDialogRequest) -> Result<Task<T, WindowError>, WindowError>,
    {
        self.check_file_dialog(ctx, mode, options)
            .and_then(|checked| {
                let mut dialogs = ctx
                    .resource_mut::<WindowFileDialogs>()
                    .ok_or(WindowError::FileDialogUnavailable)?;
                begin(&mut dialogs, checked)
            })
            .unwrap_or_else(|error| Task::ready(Err(error)))
    }

    fn check_file_dialog(
        &self,
        ctx: &ScriptCtx<'_>,
        mode: WindowFileDialogMode,
        options: &FileDialogOptions,
    ) -> Result<CheckedFileDialogRequest, WindowError> {
        check_file_dialog_options(options)?;
        let windows = ctx
            .resource::<Windows>()
            .ok_or(WindowError::MissingResource("Windows"))?;
        let dialogs = ctx.resource::<WindowFileDialogs>();
        check_file_dialog_request(&windows, dialogs.as_deref(), self.id, mode, options.clone())
    }
}

#[cfg(test)]
#[path = "../tests/window/file_dialog.rs"]
mod tests;
