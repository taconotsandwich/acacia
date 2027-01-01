use super::*;
use acacia_core::engine::window_id_from_raw;
use raw_window_handle::{DisplayHandle, HandleError, WindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};

struct Parent(Arc<AtomicBool>);
impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}
impl HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}
impl Drop for Parent {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[test]
fn an_open_dialog_retains_its_parent_after_window_removal() {
    let closed = Arc::new(AtomicBool::new(false));
    let mut windows = NativeWindowHandles::default();
    windows.insert(window_id_from_raw(4), Arc::new(Parent(closed.clone())));
    let dialog_parent = windows.get(window_id_from_raw(4)).unwrap();
    assert!(windows.get(window_id_from_raw(8)).is_none());
    windows.remove(window_id_from_raw(4));
    assert!(windows.get(window_id_from_raw(4)).is_none());
    assert!(!closed.load(Ordering::SeqCst));
    drop(dialog_parent);
    assert!(closed.load(Ordering::SeqCst));
}
