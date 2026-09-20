use std::{collections::BTreeMap, sync::Arc};

use acacia_ecs::Resource;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::WindowId;

/// A platform-owned window that can parent native dialogs and other OS UI.
pub trait NativeWindow: HasWindowHandle + HasDisplayHandle + Send + Sync {}
impl<T: HasWindowHandle + HasDisplayHandle + Send + Sync> NativeWindow for T {}

pub type NativeWindowHandle = Arc<dyn NativeWindow>;

/// The backend publishes handles when windows exist and removes them on close.
/// A dialog keeps its cloned handle until the OS has finished using its parent.
#[derive(Default)]
pub struct NativeWindowHandles(BTreeMap<WindowId, NativeWindowHandle>);
impl Resource for NativeWindowHandles {}

impl NativeWindowHandles {
    pub fn insert(&mut self, id: WindowId, window: NativeWindowHandle) {
        self.0.insert(id, window);
    }

    pub fn get(&self, id: WindowId) -> Option<NativeWindowHandle> {
        self.0.get(&id).cloned()
    }

    pub fn remove(&mut self, id: WindowId) {
        self.0.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        windows.insert(WindowId(4), Arc::new(Parent(closed.clone())));
        let dialog_parent = windows.get(WindowId(4)).unwrap();
        assert!(windows.get(WindowId(8)).is_none());
        windows.remove(WindowId(4));
        assert!(windows.get(WindowId(4)).is_none());
        assert!(!closed.load(Ordering::SeqCst));
        drop(dialog_parent);
        assert!(closed.load(Ordering::SeqCst));
    }
}
