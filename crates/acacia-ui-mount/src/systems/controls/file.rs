//! `<input type=file>` (HTML §4.10.5.1.18): the files a user chose, the
//! value HTML reads from them, the face that shows them, and the window's
//! file dialog an activation asks for.
//!
//! The face is the input's `::file-selector-button`, laid out and painted
//! as the input's `::before` box with the button's label as its text, then
//! the input's own run: "No file chosen", the one file's name or how many
//! there are. The value is in HTML's filename mode: `C:\fakepath\` and the
//! first file's name, or the empty string, and the only value a script may
//! write is the empty string, which empties the input.

use std::path::{Path, PathBuf};

use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiCommandError, UiEventId, UiEventKey, UiEventPhase, UiPropertyId, UiValue,
};
use acacia_ui_layout::DirtyFlags;
use acacia_window::{WindowFileDialogId, WindowId};

use super::{ControlKind, control_kind};
use crate::action_events::{UIActionSink, UIActionSource};
use crate::mounted::{MountedDom, MountedUIInstance};

/// What HTML puts before the first file's name in a file input's value.
pub const FAKEPATH: &str = "C:\\fakepath\\";

const MULTIPLE: &str = "multiple";
const ACCEPT: &str = "accept";

/// The extensions an `accept` wildcard offers. The engine reads no MIME
/// database, so these are the common files of each kind.
const IMAGE_EXTENSIONS: &[&str] = &[
    "apng", "avif", "bmp", "gif", "ico", "jpeg", "jpg", "png", "svg", "tif", "tiff", "webp",
];
const AUDIO_EXTENSIONS: &[&str] = &["aac", "flac", "m4a", "mp3", "oga", "ogg", "opus", "wav", "weba"];
const VIDEO_EXTENSIONS: &[&str] = &["avi", "m4v", "mkv", "mov", "mp4", "ogv", "webm"];

/// The files one file input holds, and the value HTML reads from them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileSelection {
    paths: Vec<PathBuf>,
    value: String,
}

impl FileSelection {
    fn new(paths: Vec<PathBuf>) -> Self {
        let value = paths
            .first()
            .map(|path| format!("{FAKEPATH}{}", file_name(path)))
            .unwrap_or_default();
        Self { paths, value }
    }
}

/// Where a file input's request for the window's file dialog is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDialog {
    /// The input was activated and the dialog is still to be asked for.
    Wanted,
    /// The window was asked for the dialog, and it has not answered.
    Open(WindowId, WindowFileDialogId),
}

/// Whether `node` is a file input.
pub fn is_file(view: MountedDom<'_>, node: u32) -> bool {
    control_kind(view, node) == Some(ControlKind::File)
}

/// The files `input` holds, in the order they were chosen.
pub fn files(view: MountedDom<'_>, input: u32) -> &[PathBuf] {
    view.file_selection(input).map_or(&[], |selection| &selection.paths)
}

/// `input`'s value: `C:\fakepath\` and its first file's name, or nothing.
pub fn value(view: MountedDom<'_>, input: u32) -> &str {
    view.file_selection(input).map_or("", |selection| &selection.value)
}

/// Whether `input` takes more than one file.
pub fn allows_multiple(view: MountedDom<'_>, input: u32) -> bool {
    view.value(input, MULTIPLE).is_some()
}

/// The label of `input`'s button.
pub fn button_label(view: MountedDom<'_>, input: u32) -> &'static str {
    if allows_multiple(view, input) {
        "Choose Files"
    } else {
        "Choose File"
    }
}

/// What `input`'s face says it holds.
pub fn label(view: MountedDom<'_>, input: u32) -> String {
    match files(view, input) {
        [] => "No file chosen".to_owned(),
        [one] => file_name(one).into_owned(),
        many => format!("{} files", many.len()),
    }
}

/// The file name extensions `accept` offers, lowercase and without their
/// dot: each `.ext` token, and the files of each `image/*`, `audio/*` and
/// `video/*`. Nothing, which offers every file, when `accept` is absent or
/// names a type the engine cannot turn into extensions, since a filter
/// that left such a file out would refuse what the input accepts.
pub fn accepted_extensions(view: MountedDom<'_>, input: u32) -> Vec<String> {
    let Some(accept) = view.value(input, ACCEPT) else {
        return Vec::new();
    };
    let mut extensions: Vec<String> = Vec::new();
    for token in accept.split(',').map(str::trim).filter(|token| !token.is_empty()) {
        let token = token.to_ascii_lowercase();
        let offered: Vec<String> = if let Some(extension) = token.strip_prefix('.') {
            vec![extension.to_owned()]
        } else {
            let kind = match token.as_str() {
                "image/*" => IMAGE_EXTENSIONS,
                "audio/*" => AUDIO_EXTENSIONS,
                "video/*" => VIDEO_EXTENSIONS,
                _ => return Vec::new(),
            };
            kind.iter().map(|extension| (*extension).to_owned()).collect()
        };
        for extension in offered {
            if !extensions.contains(&extension) {
                extensions.push(extension);
            }
        }
    }
    extensions
}

/// Hold `paths` as the files the user chose for `input`, the first alone
/// when it takes one file, reporting whether what it holds changed.
pub fn choose(state: &mut MountedUIInstance, input: u32, mut paths: Vec<PathBuf>) -> bool {
    if !is_file(state.view(), input) {
        return false;
    }
    if !allows_multiple(state.view(), input) {
        paths.truncate(1);
    }
    let changed = files(state.view(), input) != paths.as_slice();
    show(state, input, FileSelection::new(paths));
    changed
}

/// Write `text` as `input`'s value from a script. Only the empty string
/// may be written, and it empties the input; HTML throws on anything else.
pub fn set_value(state: &mut MountedUIInstance, input: u32, text: &str) -> Result<bool, UiCommandError> {
    if !text.is_empty() {
        return Err(UiCommandError::WrongValueKind);
    }
    Ok(choose(state, input, Vec::new()))
}

/// Ask for the window's file dialog for `input`, as activating it does. A
/// canvas asks for one at a time, so this is refused while one is asked
/// for or open.
pub fn request_dialog(state: &mut MountedUIInstance, input: u32) -> bool {
    if !is_file(state.view(), input) || state.file_dialog.is_some() {
        return false;
    }
    state.file_dialog = Some((input, FileDialog::Wanted));
    true
}

/// The file input on this canvas a file dialog was asked for, and where
/// that request is.
pub fn dialog(state: &MountedUIInstance) -> Option<(u32, FileDialog)> {
    state.file_dialog
}

/// Record where this canvas's file dialog request is, or that it is done.
pub fn set_dialog(state: &mut MountedUIInstance, dialog: Option<(u32, FileDialog)>) {
    state.file_dialog = dialog;
}

/// Publish `key` at `input` with its value as the payload: `input` and
/// `change` once the user chose files.
pub fn push_value_event(
    stream: Option<&mut UIActionSink<'_>>,
    state: &MountedUIInstance,
    canvas: acacia_core::Entity,
    input: u32,
    key: UiEventKey,
    modifiers: UiActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    let Some(text) = stream.push_text(value(state.view(), input)) else {
        return;
    };
    crate::systems::push_ui_event(
        state,
        Some(stream),
        canvas,
        UIActionSource::new(state, input),
        state.target_window,
        key,
        modifiers,
        UiActionPayloadData::Value(UiValue::text(text)),
    );
}

/// Publish `cancel` at `input`, with its value as the payload: the user
/// dismissed its file dialog or chose the files it holds. Unlike a dialog's
/// `cancel`, it bubbles (HTML §4.10.5.1.18).
pub fn push_cancel(
    stream: Option<&mut UIActionSink<'_>>,
    state: &MountedUIInstance,
    canvas: acacia_core::Entity,
    input: u32,
) {
    let key = UiEventKey {
        id: UiEventId::Input,
        phase: UiEventPhase::Cancel,
        subject: UiPropertyId::VALUE.value(),
    };
    push_value_event(stream, state, canvas, input, key, UiActionModifiers::EMPTY);
}

/// Show `input` holding nothing, when it is a file input: a node that comes
/// to be one holds no files yet. A node that is no longer one lets its files
/// and face go.
pub(crate) fn initialize_one(state: &mut MountedUIInstance, input: u32) {
    if is_file(state.view(), input) {
        show(state, input, FileSelection::default());
    } else if state.file_selection(input).is_some() {
        state.set_file_selection(input, None);
        if let Some(mut live) = state.live_node_mut(input) {
            live.set_runtime_text(None);
        }
    }
}

/// Show `input`'s face again after `name` changed what it is or shows.
pub(crate) fn attribute_changed(state: &mut MountedUIInstance, input: u32, name: &str) {
    match name {
        "type" => initialize_one(state, input),
        // `multiple` decides the button's label, which is its style's content.
        MULTIPLE => {
            if is_file(state.view(), input)
                && let Some(mut live) = state.live_node_mut(input)
            {
                live.mark_dirty(DirtyFlags::STYLE_DIRTY);
            }
        }
        _ => {}
    }
}

/// Hold `selection` as `input`'s and show its face.
fn show(state: &mut MountedUIInstance, input: u32, selection: FileSelection) {
    state.set_file_selection(input, Some(selection));
    let face = label(state.view(), input);
    if let Some(mut live) = state.live_node_mut(input) {
        live.set_runtime_text(Some(&face));
        live.mark_dirty(DirtyFlags::PAINT_DIRTY);
    }
}

fn file_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
}
