use std::cell::RefCell;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{EditorBridge, MainWindow, ToastEntry};

/// Toast severity. Maps 1:1 onto the "info"/"warn"/"error" `kind` strings the
/// Slint `ToastChip` reads to pick its icon/tint, mirroring `LogRow.level`'s
/// three-way split.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ToastKind {
    Info,
    // Reserved for the next subsystem that needs a non-fatal caution toast
    // (e.g. a build warning) -- none of the current call sites need it yet,
    // but the Slint `ToastChip` and `as_str` mapping already handle it
    // (kept in step with `LogRow.level`'s three-way split).
    #[allow(dead_code)]
    Warn,
    Error,
}

impl ToastKind {
    fn as_str(self) -> &'static str {
        match self {
            ToastKind::Info => "info",
            ToastKind::Warn => "warn",
            ToastKind::Error => "error",
        }
    }
}

/// One live toast record: the queue's internal representation. Fields are
/// `pub(super)` so the append/remove unit tests in `app/tests.rs` can inspect
/// the queue's contents directly.
pub(super) struct ToastRecord {
    pub(super) id: i32,
    pub(super) text: String,
    pub(super) kind: ToastKind,
}

/// Append a new toast to `entries`, assigning it the next id from `next_id`
/// (post-incrementing) and returning that id. Split out of `push_toast` as a
/// pure function so the id-assignment/append behaviour is unit-testable
/// without a live window.
pub(super) fn append_toast(
    entries: &mut Vec<ToastRecord>,
    next_id: &mut i32,
    kind: ToastKind,
    text: String,
) -> i32 {
    let id = *next_id;
    *next_id += 1;
    entries.push(ToastRecord { id, text, kind });
    id
}

/// Remove a toast by id (dismiss click or auto-dismiss timer). A no-op if it
/// was already removed (e.g. the user dismissed it just before the timer fired).
pub(super) fn remove_toast(entries: &mut Vec<ToastRecord>, id: i32) {
    entries.retain(|entry| entry.id != id);
}

#[derive(Default)]
struct ToastQueueState {
    next_id: i32,
    entries: Vec<ToastRecord>,
}

thread_local! {
    /// The live MainWindow toast queue, mirroring the `REFLECT`/`THUMBS`
    /// thread-locals in `shared_state.rs`: UI-thread-only state threaded
    /// across bridge callback closures. MainWindow-scoped only for v1 (see
    /// `push_toast`'s doc comment).
    static TOASTS: RefCell<ToastQueueState> = RefCell::new(ToastQueueState::default());
}

const TOAST_AUTO_DISMISS: Duration = Duration::from_secs(4);

/// Surface a transient, auto-dismissing toast in the MainWindow's toast
/// overlay. This is the one-line entry point any subsystem calls to give the
/// user hard-to-miss confirmation of a success/failure that the console (Log
/// panel, buried) and the status-bar caption (silently swallowed while a
/// selection is active) both fail to surface -- see dogfood finding X1.
///
/// Scoped to MainWindow only: the toast overlay is not mounted in
/// `FloatingPanelWindow`, so a toast fired while the relevant panel is floated
/// will not be visible there. This is a named follow-up (floating-panel toast
/// parity), not a silent gap -- the queue still holds the entry and the next
/// MainWindow paint shows it once docked.
pub(super) fn push_toast(window: &MainWindow, kind: ToastKind, message: impl Into<String>) {
    let id = TOASTS.with(|cell| {
        let mut state = cell.borrow_mut();
        let ToastQueueState { next_id, entries } = &mut *state;
        append_toast(entries, next_id, kind, message.into())
    });
    publish_toast_rows(window);

    let weak = window.as_weak();
    slint::Timer::single_shot(TOAST_AUTO_DISMISS, move || {
        if let Some(window) = weak.upgrade() {
            TOASTS.with(|cell| remove_toast(&mut cell.borrow_mut().entries, id));
            publish_toast_rows(&window);
        }
    });
}

fn publish_toast_rows(window: &MainWindow) {
    let rows: Vec<ToastEntry> = TOASTS.with(|cell| {
        cell.borrow()
            .entries
            .iter()
            .map(|entry| ToastEntry {
                id: entry.id,
                text: SharedString::from(entry.text.as_str()),
                kind: SharedString::from(entry.kind.as_str()),
            })
            .collect()
    });
    window
        .global::<EditorBridge>()
        .set_toast_rows(ModelRc::new(VecModel::from(rows)));
}

/// Wire the toast overlay's dismiss callback (a chip's click). Shares the same
/// removal path the auto-dismiss timer in `push_toast` uses.
pub(super) fn wire_toast_actions(window: &MainWindow) {
    let bridge = window.global::<EditorBridge>();
    let weak = window.as_weak();
    bridge.on_dismiss_toast(move |id| {
        if let Some(window) = weak.upgrade() {
            TOASTS.with(|cell| remove_toast(&mut cell.borrow_mut().entries, id));
            publish_toast_rows(&window);
        }
    });
}
