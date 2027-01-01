use std::{collections::BTreeMap, sync::Arc};

use acacia_ecs::Resource;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use acacia_core::WindowId;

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
#[path = "tests/native/mod.rs"]
mod tests;
