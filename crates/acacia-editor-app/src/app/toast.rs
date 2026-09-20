use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{EditorBridge, MainWindow, ToastEntry};

use super::action_surface::ActionSurface;

pub(super) use acacia_editor_host::notifications::NotificationKind as ToastKind;

use acacia_editor_host::notifications::{NotificationQueue, AUTO_DISMISS};

pub(super) struct ToastQueue {
    state: Rc<RefCell<NotificationQueue>>,
}

impl ToastQueue {
    pub(super) fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(NotificationQueue::default())),
        }
    }

    pub(super) fn clear(&self) {
        self.state.borrow_mut().clear();
    }

    pub(super) fn push(&self, window: &MainWindow, kind: ToastKind, message: impl Into<String>) {
        let id = self.state.borrow_mut().push(kind, message.into());
        publish_toast_rows(window, &self.state);

        let state = Rc::downgrade(&self.state);
        let weak_window = window.as_weak();
        slint::Timer::single_shot(AUTO_DISMISS, move || {
            let (Some(state), Some(window)) = (state.upgrade(), weak_window.upgrade()) else {
                return;
            };
            state.borrow_mut().dismiss(id);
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
            state.borrow_mut().dismiss(id);
            publish_toast_rows(&window, &state);
        });
    }
}

fn publish_toast_rows(window: &MainWindow, state: &RefCell<NotificationQueue>) {
    let rows: Vec<ToastEntry> = state
        .borrow()
        .entries()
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
