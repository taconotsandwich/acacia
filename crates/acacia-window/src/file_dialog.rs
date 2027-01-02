//! The file dialogs a window is asked to show, and what they answer.
//!
//! Both UI file inputs and script file dialog calls share this resource, so a
//! window shows at most one file dialog at a time. A host that can show the
//! platform's file dialog turns `native` on, takes each request, shows it over
//! the window that asked and finishes it with the files chosen, with nothing
//! when the user dismissed it, or with why it could not be shown. A host with
//! no file dialog leaves `native` off, and requests are refused as unavailable.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_core::{Task, TaskHandle, WindowId};
use acacia_ecs::{Resource, World};

use crate::{WindowError, Windows};

/// Names one file dialog request, unique across windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowFileDialogId(u64);

/// Whether a native file dialog opens existing files or chooses a save path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowFileDialogMode {
    Open,
    Save,
}

/// A named file type filter offered by a native file dialog.
///
/// Each entry in [`Self::extensions`] is given without its leading dot (for
/// example `"png"`, `"txt"`). `"*"` alone matches every file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

impl FileDialogFilter {
    pub fn new(name: impl Into<String>, extensions: Vec<String>) -> Self {
        Self {
            name: name.into(),
            extensions,
        }
    }
}

/// Options for opening or saving a file through a native file dialog.
///
/// Each filter extension in [`Self::filters`] is given without its leading
/// dot; `"*"` alone matches every file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileDialogOptions {
    pub title: Option<String>,
    pub directory: Option<String>,
    pub default_name: Option<String>,
    pub filters: Vec<FileDialogFilter>,
    pub allow_multiple: bool,
}

impl FileDialogOptions {
    /// Replaces [`Self::title`].
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Replaces [`Self::directory`].
    pub fn with_directory(mut self, directory: impl Into<String>) -> Self {
        self.directory = Some(directory.into());
        self
    }

    /// Replaces [`Self::default_name`].
    pub fn with_default_name(mut self, default_name: impl Into<String>) -> Self {
        self.default_name = Some(default_name.into());
        self
    }

    /// Replaces [`Self::filters`].
    pub fn with_filters(mut self, filters: Vec<FileDialogFilter>) -> Self {
        self.filters = filters;
        self
    }

    /// Replaces [`Self::allow_multiple`].
    pub fn with_allow_multiple(mut self, allow_multiple: bool) -> Self {
        self.allow_multiple = allow_multiple;
        self
    }
}

/// One file dialog for the host to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFileDialogRequest {
    pub id: WindowFileDialogId,
    /// The window the dialog belongs over.
    pub window: WindowId,
    /// Whether the dialog opens files or picks a save destination.
    pub mode: WindowFileDialogMode,
    /// Optional dialog title.
    pub title: Option<String>,
    /// Optional starting directory.
    pub directory: Option<String>,
    /// Optional default file name.
    pub default_name: Option<String>,
    /// Whether the user may choose more than one file (open dialogs only).
    pub multiple: bool,
    /// Named file type filters; empty offers every file.
    pub filters: Vec<FileDialogFilter>,
}

/// Failure showing a native file dialog over a window.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WindowFileDialogError {
    #[error("{0}")]
    Unavailable(String),
}

/// What one file dialog answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFileDialogResult {
    pub id: WindowFileDialogId,
    /// The files chosen, `None` when the user dismissed the dialog, or why
    /// it could not be shown.
    pub result: Result<Option<Vec<PathBuf>>, WindowFileDialogError>,
}

type DialogAnswer = Result<Option<Vec<String>>, WindowError>;

#[derive(Debug, Default)]
struct AnswerSlot(Mutex<Option<DialogAnswer>>);

impl AnswerSlot {
    fn lock(&self) -> MutexGuard<'_, Option<DialogAnswer>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle(&self, answer: DialogAnswer) {
        let mut settled = self.lock();
        if settled.is_none() {
            *settled = Some(answer);
        }
    }
}

struct AwaitedFileDialogAnswer {
    slot: Arc<AnswerSlot>,
}

impl TaskHandle<Option<Vec<String>>, WindowError> for AwaitedFileDialogAnswer {
    fn is_done(&self) -> bool {
        self.slot.lock().is_some()
    }

    fn try_take(&mut self) -> Option<DialogAnswer> {
        self.slot.lock().take()
    }
}

/// Settled with [`WindowError::UnknownWindow`] when dropped unanswered (e.g.
/// when the window closes or the world tears down while the dialog is open).
#[derive(Debug)]
struct OwedFileDialogAnswer {
    window: WindowId,
    slot: Arc<AnswerSlot>,
}

impl Drop for OwedFileDialogAnswer {
    fn drop(&mut self) {
        self.slot.settle(Err(WindowError::UnknownWindow(self.window)));
    }
}

#[derive(Debug)]
struct WindowFileDialogPromise(OwedFileDialogAnswer);

impl WindowFileDialogPromise {
    fn new(window: WindowId) -> (Self, Task<Option<Vec<String>>, WindowError>) {
        let slot = Arc::new(AnswerSlot::default());
        let task = acacia_core::engine::task_from_handle(AwaitedFileDialogAnswer { slot: slot.clone() });
        (Self(OwedFileDialogAnswer { window, slot }), task)
    }

    fn settle(self, answer: DialogAnswer) {
        self.0.slot.settle(answer);
    }
}

#[derive(Debug)]
struct ActiveFileDialog {
    request: WindowFileDialogRequest,
    pending: bool,
    promise: Option<WindowFileDialogPromise>,
}

/// The file dialogs asked of each window and their answers. A window shows
/// one at a time, as a platform file dialog holds its window until it is
/// answered.
#[derive(Debug, Default)]
pub struct WindowFileDialogs {
    native: bool,
    next: u64,
    /// Each window's unanswered request, whether the host has yet to take it,
    /// and an optional script promise to settle on completion or window close.
    current: BTreeMap<WindowId, ActiveFileDialog>,
    results: BTreeMap<WindowId, Vec<WindowFileDialogResult>>,
}

impl Resource for WindowFileDialogs {}

impl WindowFileDialogs {
    /// Whether a host shows the dialogs asked here.
    pub fn native(&self) -> bool {
        self.native
    }

    pub fn set_native(&mut self, native: bool) {
        self.native = native;
    }

    /// Whether `window` currently has an unanswered file dialog (from UI or script).
    pub fn has_open(&self, window: WindowId) -> bool {
        self.current.contains_key(&window)
    }

    /// Whether any request is waiting to be taken by the host.
    pub fn has_pending_requests(&self) -> bool {
        self.current.values().any(|active| active.pending)
    }

    /// Ask for an open file dialog over `window` (used by UI file inputs).
    /// Refused when no host shows file dialogs, or while `window` has one
    /// still unanswered.
    pub fn open(&mut self, window: WindowId, multiple: bool, extensions: Vec<String>) -> Option<WindowFileDialogId> {
        if !self.native || self.current.contains_key(&window) {
            return None;
        }
        self.next = self.next.checked_add(1)?;
        let id = WindowFileDialogId(self.next);
        let filters = if extensions.is_empty() {
            Vec::new()
        } else {
            vec![FileDialogFilter {
                name: "Accepted files".to_owned(),
                extensions,
            }]
        };
        let request = WindowFileDialogRequest {
            id,
            window,
            mode: WindowFileDialogMode::Open,
            title: None,
            directory: None,
            default_name: None,
            multiple,
            filters,
        };
        self.current.insert(
            window,
            ActiveFileDialog {
                request,
                pending: true,
                promise: None,
            },
        );
        Some(id)
    }

    /// Begin a script open or save file dialog over `window` and return the
    /// [`Task`] that settles when the user answers, the host reports an error,
    /// or the window closes.
    pub(crate) fn begin_task(
        &mut self,
        window: WindowId,
        mode: WindowFileDialogMode,
        options: FileDialogOptions,
    ) -> Result<Task<Option<Vec<String>>, WindowError>, WindowError> {
        check_file_dialog_options(&options)?;
        if !self.native {
            return Err(WindowError::FileDialogUnavailable);
        }
        if self.current.contains_key(&window) {
            return Err(WindowError::FileDialogBusy);
        }
        let next = self.next.checked_add(1).ok_or(WindowError::FileDialogUnavailable)?;
        self.next = next;
        let id = WindowFileDialogId(next);
        let request = WindowFileDialogRequest {
            id,
            window,
            mode,
            title: options.title,
            directory: options.directory,
            default_name: options.default_name,
            multiple: mode == WindowFileDialogMode::Open && options.allow_multiple,
            filters: options.filters,
        };
        let (promise, task) = WindowFileDialogPromise::new(window);
        self.current.insert(
            window,
            ActiveFileDialog {
                request,
                pending: true,
                promise: Some(promise),
            },
        );
        Ok(task)
    }

    /// The requests the host has not taken yet. A request stays unanswered
    /// once taken, until the host finishes it.
    pub fn take_requests(&mut self) -> Vec<WindowFileDialogRequest> {
        self.current
            .values_mut()
            .filter_map(|active| std::mem::take(&mut active.pending).then(|| active.request.clone()))
            .collect()
    }

    /// Answer the request `id` over `window`. Only the request it names is
    /// answered, and only once.
    pub fn finish(
        &mut self,
        window: WindowId,
        id: WindowFileDialogId,
        result: Result<Option<Vec<PathBuf>>, WindowFileDialogError>,
    ) -> bool {
        if self.current.get(&window).is_none_or(|active| active.request.id != id) {
            return false;
        }
        let active = self.current.remove(&window).expect("checked present");
        if let Some(promise) = active.promise {
            let answer = match result {
                Ok(None) => Ok(None),
                Ok(Some(paths)) => paths_to_utf8(paths).map(Some),
                Err(WindowFileDialogError::Unavailable(reason)) => {
                    tracing::warn!(window = window.value(), dialog = id.0, %reason, "file dialog unavailable");
                    Err(WindowError::FileDialogUnavailable)
                }
            };
            promise.settle(answer);
        } else {
            self.results
                .entry(window)
                .or_default()
                .push(WindowFileDialogResult { id, result });
        }
        true
    }

    /// Cancel any active dialog request on `window` without disturbing prior
    /// completed UI dialog results on that window.
    pub fn cancel_active(&mut self, window: WindowId) -> bool {
        self.current.remove(&window).is_some()
    }

    /// Forget `window`, settling any pending script dialog on it with
    /// [`WindowError::UnknownWindow`] so nothing waits forever.
    pub fn remove_window(&mut self, window: WindowId) {
        self.current.remove(&window);
        self.results.remove(&window);
    }

    /// Remove and return the answer to `id` over `window`, leaving any other
    /// answer on that window.
    pub fn take_result(&mut self, window: WindowId, id: WindowFileDialogId) -> Option<WindowFileDialogResult> {
        let results = self.results.get_mut(&window)?;
        let index = results.iter().position(|result| result.id == id)?;
        let taken = results.remove(index);
        if results.is_empty() {
            self.results.remove(&window);
        }
        Some(taken)
    }

    /// Whether `id` over `window` is still waiting for its answer.
    pub fn is_open(&self, window: WindowId, id: WindowFileDialogId) -> bool {
        self.current.get(&window).is_some_and(|active| active.request.id == id)
    }
}

/// Convert every path to UTF-8, reporting an error if any path is not valid
/// Unicode rather than dropping it from the list.
fn paths_to_utf8(paths: Vec<PathBuf>) -> Result<Vec<String>, WindowError> {
    let mut converted = Vec::with_capacity(paths.len());
    for path in paths {
        let text = path
            .into_os_string()
            .into_string()
            .map_err(|_| WindowError::InvalidFileDialogPath)?;
        converted.push(text);
    }
    Ok(converted)
}

/// Validate [`FileDialogOptions`] filters: each filter must have a non-empty
/// name and at least one extension; each extension must omit the leading dot,
/// and `"*"` alone matches every file.
pub fn check_file_dialog_options(options: &FileDialogOptions) -> Result<(), WindowError> {
    for filter in &options.filters {
        if filter.name.trim().is_empty() {
            return Err(WindowError::InvalidFileDialogFilter(
                "file dialog filter name must not be empty".to_owned(),
            ));
        }
        if filter.name.contains('\0') {
            return Err(WindowError::InvalidFileDialogFilter(
                "file dialog filter name must not contain NUL".to_owned(),
            ));
        }
        if filter.extensions.is_empty() {
            return Err(WindowError::InvalidFileDialogFilter(format!(
                "file dialog filter {:?} must list at least one extension",
                filter.name
            )));
        }
        for extension in &filter.extensions {
            check_filter_extension(extension)?;
        }
    }
    Ok(())
}

fn check_filter_extension(extension: &str) -> Result<(), WindowError> {
    if extension == "*" {
        return Ok(());
    }
    if extension.is_empty() {
        return Err(WindowError::InvalidFileDialogFilter(
            "file dialog filter extension must not be empty".to_owned(),
        ));
    }
    if extension.contains('.') {
        return Err(WindowError::InvalidFileDialogFilter(format!(
            "file dialog filter extension {extension:?} must be given without a dot"
        )));
    }
    if extension.contains('*') {
        return Err(WindowError::InvalidFileDialogFilter(format!(
            "file dialog filter wildcard {extension:?} must be `*` alone"
        )));
    }
    if extension.contains('/')
        || extension.contains('\\')
        || extension.contains('\0')
        || extension.chars().any(char::is_whitespace)
    {
        return Err(WindowError::InvalidFileDialogFilter(format!(
            "file dialog filter extension {extension:?} contains invalid characters"
        )));
    }
    Ok(())
}

/// A validated file dialog request ready to apply to [`WindowFileDialogs`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedFileDialogRequest {
    window: WindowId,
    mode: WindowFileDialogMode,
    options: FileDialogOptions,
}

impl CheckedFileDialogRequest {
    pub fn window(&self) -> WindowId {
        self.window
    }

    pub fn mode(&self) -> WindowFileDialogMode {
        self.mode
    }
}

/// Validate options, window existence, host availability and busy state before
/// starting a file dialog.
pub fn check_file_dialog_request(
    windows: &Windows,
    dialogs: Option<&WindowFileDialogs>,
    id: WindowId,
    mode: WindowFileDialogMode,
    options: FileDialogOptions,
) -> Result<CheckedFileDialogRequest, WindowError> {
    check_file_dialog_options(&options)?;
    if !windows.contains(id) {
        return Err(WindowError::UnknownWindow(id));
    }
    let Some(dialogs) = dialogs else {
        return Err(WindowError::FileDialogUnavailable);
    };
    if !dialogs.native() {
        return Err(WindowError::FileDialogUnavailable);
    }
    if dialogs.has_open(id) {
        return Err(WindowError::FileDialogBusy);
    }
    Ok(CheckedFileDialogRequest {
        window: id,
        mode,
        options,
    })
}

/// Begin an open file dialog from a checked request.
pub fn apply_open_file_dialog(
    dialogs: &mut WindowFileDialogs,
    request: CheckedFileDialogRequest,
) -> Result<Task<Option<Vec<String>>, WindowError>, WindowError> {
    dialogs.begin_task(request.window, WindowFileDialogMode::Open, request.options)
}

/// Begin a save file dialog from a checked request.
pub fn apply_save_file_dialog(
    dialogs: &mut WindowFileDialogs,
    request: CheckedFileDialogRequest,
) -> Result<Task<Option<String>, WindowError>, WindowError> {
    let task = dialogs.begin_task(request.window, WindowFileDialogMode::Save, request.options)?;
    Ok(task.map(|chosen| Ok(chosen.and_then(|paths| paths.into_iter().next()))))
}

/// Check and begin an open file dialog on `world`.
pub fn open_window_file_dialog(
    world: &mut World,
    id: WindowId,
    options: FileDialogOptions,
) -> Result<Task<Option<Vec<String>>, WindowError>, WindowError> {
    check_file_dialog_options(&options)?;
    let checked = {
        let windows = world
            .get_resource::<Windows>()
            .ok_or(WindowError::MissingResource("Windows"))?;
        let dialogs = world.get_resource::<WindowFileDialogs>();
        check_file_dialog_request(&windows, dialogs.as_deref(), id, WindowFileDialogMode::Open, options)?
    };
    let mut dialogs = world
        .get_resource_mut::<WindowFileDialogs>()
        .ok_or(WindowError::FileDialogUnavailable)?;
    apply_open_file_dialog(&mut dialogs, checked)
}

/// Check and begin a save file dialog on `world`.
pub fn save_window_file_dialog(
    world: &mut World,
    id: WindowId,
    options: FileDialogOptions,
) -> Result<Task<Option<String>, WindowError>, WindowError> {
    check_file_dialog_options(&options)?;
    let checked = {
        let windows = world
            .get_resource::<Windows>()
            .ok_or(WindowError::MissingResource("Windows"))?;
        let dialogs = world.get_resource::<WindowFileDialogs>();
        check_file_dialog_request(&windows, dialogs.as_deref(), id, WindowFileDialogMode::Save, options)?
    };
    let mut dialogs = world
        .get_resource_mut::<WindowFileDialogs>()
        .ok_or(WindowError::FileDialogUnavailable)?;
    apply_save_file_dialog(&mut dialogs, checked)
}

#[cfg(test)]
#[path = "tests/file_dialog/mod.rs"]
mod tests;
