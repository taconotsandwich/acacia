use std::collections::BTreeSet;

use acacia_ecs::Resource;

use acacia_core::WindowId;

/// Windows whose native close gesture must be answered by the application.
/// After consuming a request, an application either keeps the window open or
/// closes it explicitly through `WindowCommands::request_close_for`.
#[derive(Default)]
pub struct WindowCloseRequests {
    deferred: BTreeSet<WindowId>,
    pending: BTreeSet<WindowId>,
}
impl Resource for WindowCloseRequests {}

impl WindowCloseRequests {
    pub fn defer(&mut self, window: WindowId) {
        self.deferred.insert(window);
    }

    /// Record a native gesture, returning whether the backend must keep its
    /// window alive for the application's answer.
    pub fn request(&mut self, window: WindowId) -> bool {
        if !self.deferred.contains(&window) {
            return false;
        }
        self.pending.insert(window);
        true
    }

    pub fn take(&mut self, window: WindowId) -> bool {
        self.pending.remove(&window)
    }

    pub fn forget(&mut self, window: WindowId) {
        self.deferred.remove(&window);
        self.pending.remove(&window);
    }
}

#[cfg(test)]
#[path = "tests/close/mod.rs"]
mod tests;
