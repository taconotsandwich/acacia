//! The file dialogs a window is asked to show, and what they answer.
//!
//! The UI asks for one when a file input is activated: whether the user may
//! choose more than one file, and the extensions the input accepts. A host
//! that can show the platform's file dialog turns `native` on, takes each
//! request, shows it over the window that asked and finishes it with the
//! files chosen, with nothing when the user dismissed it, or with why it
//! could not be shown. A host with no file dialog leaves `native` off, and
//! nothing is asked of it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_ecs::Resource;

use crate::WindowId;

/// Names one file dialog request, unique across windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowFileDialogId(u64);

/// One file dialog for the host to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFileDialogRequest {
    pub id: WindowFileDialogId,
    /// The window the dialog belongs over.
    pub window: WindowId,
    /// Whether the user may choose more than one file.
    pub multiple: bool,
    /// The file name extensions to offer, lowercase and without their dot;
    /// empty offers every file.
    pub extensions: Vec<String>,
}

/// Failure showing a native file dialog over a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowFileDialogError {
    Unavailable(String),
}

impl std::fmt::Display for WindowFileDialogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for WindowFileDialogError {}

/// What one file dialog answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFileDialogResult {
    pub id: WindowFileDialogId,
    /// The files chosen, `None` when the user dismissed the dialog, or why
    /// it could not be shown.
    pub result: Result<Option<Vec<PathBuf>>, WindowFileDialogError>,
}

/// The file dialogs asked of each window and their answers. A window shows
/// one at a time, as a platform file dialog holds its window until it is
/// answered.
#[derive(Debug, Default)]
pub struct WindowFileDialogs {
    native: bool,
    next: u64,
    /// Each window's unanswered request, and whether the host has yet to
    /// take it.
    current: BTreeMap<WindowId, (WindowFileDialogRequest, bool)>,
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

    /// Ask for a file dialog over `window`. Refused when no host shows file
    /// dialogs, or while `window` has one still unanswered.
    pub fn open(&mut self, window: WindowId, multiple: bool, extensions: Vec<String>) -> Option<WindowFileDialogId> {
        if !self.native || self.current.contains_key(&window) {
            return None;
        }
        self.next = self.next.checked_add(1)?;
        let id = WindowFileDialogId(self.next);
        let request = WindowFileDialogRequest {
            id,
            window,
            multiple,
            extensions,
        };
        self.current.insert(window, (request, true));
        Some(id)
    }

    /// The requests the host has not taken yet. A request stays unanswered
    /// once taken, until the host finishes it.
    pub fn take_requests(&mut self) -> Vec<WindowFileDialogRequest> {
        self.current
            .values_mut()
            .filter_map(|(request, pending)| std::mem::take(pending).then(|| request.clone()))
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
        if self.current.get(&window).is_none_or(|(request, _)| request.id != id) {
            return false;
        }
        self.current.remove(&window);
        self.results
            .entry(window)
            .or_default()
            .push(WindowFileDialogResult { id, result });
        true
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
        self.current.get(&window).is_some_and(|(request, _)| request.id == id)
    }
}

#[cfg(test)]
#[path = "tests/file_dialog/mod.rs"]
mod tests;
