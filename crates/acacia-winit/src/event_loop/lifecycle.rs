#[cfg(target_os = "ios")]
impl AcaciaApp {
    fn ios_scene_ready(&self) -> bool {
        let scene = ios_scene::snapshot();
        scene.active && scene == self.scene_state
    }

    fn sync_ios_scene(&mut self, event_loop: &ActiveEventLoop) {
        // Read the latest main-thread state rather than replay queued callbacks
        // that may already have been superseded by a disconnect/reconnect.
        let next = ios_scene::snapshot();
        let transition = self.scene_state.transition_to(next);
        if transition.suspend {
            self.suspend_primary_window();
            self.surfaces.clear();
            for work in self.surface_work.values_mut() {
                work.suspended = true;
            }
            let ids: Vec<_> = self.windows.keys().copied().collect();
            for id in ids {
                self.update_window_state(id, |state| state.focused = false);
                self.push_window_event(id, WindowEventKind::Focused(false));
            }
            self.touch_slots.fill(None);
        }
        if transition.detach {
            // Preserve each logical/native window and its configuration across
            // reconnection, including secondary windows. Only the old scene
            // association and its GPU surfaces are discarded.
            self.surfaces.clear();
            for window in self.windows.values() {
                if let Err(error) = ios_scene::detach_window(window) {
                    tracing::error!(%error, "failed to detach window from UIKit scene");
                }
            }
        }
        if transition.resume {
            for window in self.windows.values() {
                if let Err(error) = ios_scene::attach_window(window) {
                    tracing::error!(%error, "failed to reattach window to UIKit scene");
                    event_loop.exit();
                    return;
                }
            }
            self.last_frame_start = None;
            self.resume_primary_window(event_loop);
            let ids: Vec<_> = self.windows.keys().copied().collect();
            for id in ids {
                self.ensure_surface_for(id);
                let work = self.surface_work.entry(id).or_default();
                work.suspended = false;
                work.reconfigured();
            }
        }
    }
}
