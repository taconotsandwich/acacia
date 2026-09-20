use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use slint::ComponentHandle;

use crate::FloatingPanelWindow;

pub(super) struct FloatingWindows {
    windows: RefCell<Vec<FloatingPanelWindow>>,
    pending_drop: Rc<RefCell<Vec<PendingFloatingDrop>>>,
    next_pending_drop_id: Cell<u64>,
}

struct PendingFloatingDrop {
    id: u64,
    _retained_windows: Vec<FloatingPanelWindow>,
}

impl FloatingWindows {
    pub(super) fn new() -> Self {
        Self {
            windows: RefCell::new(Vec::new()),
            pending_drop: Rc::new(RefCell::new(Vec::new())),
            next_pending_drop_id: Cell::new(0),
        }
    }

    pub(super) fn for_each(&self, mut f: impl FnMut(&FloatingPanelWindow)) {
        for weak in self.weak_snapshot() {
            if let Some(floating) = weak.upgrade() {
                f(&floating);
            }
        }
    }

    pub(super) fn find_map<T>(
        &self,
        mut f: impl FnMut(&FloatingPanelWindow) -> Option<T>,
    ) -> Option<T> {
        self.weak_snapshot().into_iter().find_map(|weak| {
            let floating = weak.upgrade()?;
            f(&floating)
        })
    }

    fn weak_snapshot(&self) -> Vec<slint::Weak<FloatingPanelWindow>> {
        self.windows
            .borrow()
            .iter()
            .map(|floating| floating.as_weak())
            .collect()
    }

    pub(super) fn contains(&self, panel: &str) -> bool {
        self.find_map(|floating| (floating.get_panel_id().as_str() == panel).then_some(()))
            .is_some()
    }

    pub(super) fn retain_window(&self, floating: FloatingPanelWindow) {
        self.windows.borrow_mut().push(floating);
    }

    pub(super) fn remove_panel(&self, panel: &str) {
        let windows = std::mem::take(&mut *self.windows.borrow_mut());
        let (removed, retained): (Vec<_>, Vec<_>) = windows
            .into_iter()
            .partition(|floating| floating.get_panel_id().as_str() == panel);
        *self.windows.borrow_mut() = retained;

        for window in &removed {
            let _ = window.hide();
        }
        // Dock-back can run from inside floating-window input dispatch. Keep the
        // components application-owned until that dispatch unwinds.
        if !removed.is_empty() {
            let id = self.next_pending_drop_id.get();
            self.next_pending_drop_id.set(
                id.checked_add(1)
                    .expect("floating-window deferred-drop id overflow"),
            );
            self.pending_drop.borrow_mut().push(PendingFloatingDrop {
                id,
                _retained_windows: removed,
            });
            let pending_drop = Rc::downgrade(&self.pending_drop);
            slint::Timer::single_shot(Duration::ZERO, move || {
                let Some(pending_drop) = pending_drop.upgrade() else {
                    return;
                };
                let removed = {
                    let mut pending_drop = pending_drop.borrow_mut();
                    pending_drop
                        .iter()
                        .position(|pending| pending.id == id)
                        .map(|index| pending_drop.swap_remove(index))
                };
                drop(removed);
            });
        }
    }

    pub(super) fn hide_all_windows(&self) {
        self.for_each(|window| {
            let _ = window.hide();
        });
    }

    pub(super) fn release_all_windows(&self) {
        self.hide_all_windows();
        let active = std::mem::take(&mut *self.windows.borrow_mut());
        let pending = std::mem::take(&mut *self.pending_drop.borrow_mut());
        drop((active, pending));
    }
}
