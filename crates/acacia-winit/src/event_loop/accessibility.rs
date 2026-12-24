use acacia_window::WindowAccessibility;
use accesskit_winit::{Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent};

use super::AcaciaApp;

impl AcaciaApp {
    /// Hand each window's adapter what the engine published for it.
    ///
    /// Runs once a frame, after the schedule: the exchange keeps a window's
    /// meaning between frames and hands over only what changed, so a still
    /// frame sends the platform nothing.
    pub(super) fn publish_accessibility(&mut self) {
        let adapters = &mut self.accessibility;
        let Some(mut accessibility) = self.app.world.get_resource_mut::<WindowAccessibility>() else {
            return;
        };
        for (id, adapter) in adapters.iter_mut() {
            let Some(update) = accessibility.take_update(*id) else {
                continue;
            };
            let Some(update) = crate::accessibility::tree_update(&update) else {
                continue;
            };
            // A client that is not listening is not sent to, and asks for a
            // whole tree when it starts.
            adapter.update_if_active(|| update);
        }
    }

    /// Take what a platform accessibility client said about one window.
    pub(super) fn on_accessibility_event(&mut self, event: AccessKitEvent) {
        let Some(id) = self.native_window_ids.get(&event.window_id).copied() else {
            return;
        };
        let Some(mut accessibility) = self.app.world.get_resource_mut::<WindowAccessibility>() else {
            return;
        };
        match event.window_event {
            // A client that has just started listening holds nothing, so the
            // next thing it is sent is everything.
            AccessKitWindowEvent::InitialTreeRequested => accessibility.resend(id),
            AccessKitWindowEvent::ActionRequested(request) => {
                if let Some((target, asked)) = crate::accessibility::window_request(&request) {
                    accessibility.request(id, target, asked);
                }
            }
            // The client stopped listening. What the window means is still
            // published; nothing is sent again until it asks for a tree.
            AccessKitWindowEvent::AccessibilityDeactivated => return,
        }
        // The next frame sends the tree or carries out the action.
        self.request_event_update();
    }
}
