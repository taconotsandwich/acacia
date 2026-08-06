use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{EditorBridge, MainWindow, ToastEntry};

use super::action_surface::ActionSurface;

/// Toast severity. Maps 1:1 onto the "info"/"warn"/"error" `kind` strings the
/// Slint `ToastChip` reads to pick its icon/tint, mirroring `LogRow.level`'s
/// three-way split.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ToastKind {
    Info,
    // A non-fatal caution: the action went through, but the result needs a
    // second look (e.g. a Build Scripts run that succeeded but produced a
    // descriptor-manifest warning -- see the background build coordinator).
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
/// (post-incrementing) and returning that id.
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

pub(super) struct ToastQueue {
    state: Rc<RefCell<ToastQueueState>>,
}

impl ToastQueue {
    pub(super) fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(ToastQueueState::default())),
        }
    }

    pub(super) fn clear(&self) {
        let mut state = self.state.borrow_mut();
        state.entries.clear();
        state.next_id = 0;
    }

    pub(super) fn push(&self, window: &MainWindow, kind: ToastKind, message: impl Into<String>) {
        let id = {
            let mut state = self.state.borrow_mut();
            let ToastQueueState { next_id, entries } = &mut *state;
            append_toast(entries, next_id, kind, message.into())
        };
        publish_toast_rows(window, &self.state);

        let state = Rc::downgrade(&self.state);
        let weak_window = window.as_weak();
        slint::Timer::single_shot(TOAST_AUTO_DISMISS, move || {
            let (Some(state), Some(window)) = (state.upgrade(), weak_window.upgrade()) else {
                return;
            };
            remove_toast(&mut state.borrow_mut().entries, id);
            publish_toast_rows(&window, &state);
        });
    }

    pub(super) fn wire_actions(&self, surface: ActionSurface<'_>) {
        let window = surface.main_window();
        let bridge = surface.global::<EditorBridge>();
        let state = Rc::downgrade(&self.state);
        let weak_window = window.as_weak();
        bridge.on_dismiss_toast(move |id| {
            let (Some(state), Some(window)) = (state.upgrade(), weak_window.upgrade()) else {
                return;
            };
            remove_toast(&mut state.borrow_mut().entries, id);
            publish_toast_rows(&window, &state);
        });
    }
}

const TOAST_AUTO_DISMISS: Duration = Duration::from_secs(4);

fn publish_toast_rows(window: &MainWindow, state: &RefCell<ToastQueueState>) {
    let rows: Vec<ToastEntry> = state
        .borrow()
        .entries
        .iter()
        .map(|entry| ToastEntry {
            id: entry.id,
            text: SharedString::from(entry.text.as_str()),
            kind: SharedString::from(entry.kind.as_str()),
        })
        .collect();
    window
        .global::<EditorBridge>()
        .set_toast_rows(ModelRc::new(VecModel::from(rows)));
}
