#[cfg(target_os = "ios")]
use acacia_window::WindowCommands;
#[cfg(target_os = "ios")]
use winit::event_loop::ActiveEventLoop;

#[cfg(target_os = "ios")]
use super::AcaciaApp;
#[cfg(target_os = "ios")]
use super::app_state::run_unrendered_lifecycle_step;
#[cfg(target_os = "ios")]
use super::input::{TouchKind, emit_touch_control_events};
#[cfg(target_os = "ios")]
use super::ios_scene::{self, IosLifecycleDelivery};

#[cfg(target_os = "ios")]
impl AcaciaApp {
    pub(super) fn ios_scene_ready(&self) -> bool {
        self.scene_state.is_ready(ios_scene::snapshot())
    }

    pub(super) fn on_ios_suspended(&mut self, event_loop: &ActiveEventLoop) {
        let live = ios_scene::snapshot();
        let ready = self.scene_state.is_ready(live);
        let delivery = self.ios_lifecycle.on_suspended(ready, live.active);
        self.apply_ios_lifecycle_delivery(event_loop, delivery);
    }

    pub(super) fn on_ios_memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        let live = ios_scene::snapshot();
        let ready = self.scene_state.is_ready(live);
        let delivery = self.ios_lifecycle.on_memory_warning(ready, live.active);
        self.apply_ios_lifecycle_delivery(event_loop, delivery);
    }

    pub(super) fn flush_pending_ios_lifecycle(&mut self, event_loop: &ActiveEventLoop) {
        let live = ios_scene::snapshot();
        let ready = self.scene_state.is_ready(live);
        let delivery = self.ios_lifecycle.on_about_to_wait(ready, live.active);
        self.apply_ios_lifecycle_delivery(event_loop, delivery);
    }

    fn apply_ios_lifecycle_delivery(&mut self, event_loop: &ActiveEventLoop, delivery: IosLifecycleDelivery) {
        let IosLifecycleDelivery::DeliverNow { sync_inactive_scene } = delivery else {
            return;
        };
        if sync_inactive_scene {
            self.sync_ios_scene(event_loop);
        }
        self.deliver_ios_lifecycle_update(event_loop);
    }

    /// Run one update-only tick while the iOS scene is not ready so suspend
    /// and low-memory signals reach observers without touching Metal surfaces
    /// or dropping pending render demand.
    fn deliver_ios_lifecycle_update(&mut self, event_loop: &ActiveEventLoop) {
        let queued_between_frames = self
            .app
            .world
            .get_resource::<WindowCommands>()
            .map_or(0, |commands| commands.queue.len());
        self.advance_window_input_frames();
        let event_reported = self.event_reported.take();
        run_unrendered_lifecycle_step(&mut self.app, event_reported, &mut self.surface_work);
        self.process_window_commands(event_loop, queued_between_frames);
    }

    pub(super) fn sync_ios_scene(&mut self, event_loop: &ActiveEventLoop) {
        // Read the latest main-thread state rather than replay queued callbacks
        // that may already have been superseded by a disconnect/reconnect.
        let next = ios_scene::snapshot();
        let transition = self.scene_state.transition_to(next);
        if transition.suspend {
            if let Some((&id, _)) = self.windows.iter().find(|(_, window)| window.has_focus()) {
                self.scene_key_window = Some(id);
            }
            self.suspend_primary_window();
            self.surfaces.clear();
            for work in self.surface_work.values_mut() {
                work.suspended = true;
            }
            let ids: Vec<_> = self.windows.keys().copied().collect();
            for id in ids {
                self.report_window_focus(id, false);
            }
            for slot in 0..self.touch_slots.len() {
                if self.touch_slots[slot].take().is_some() {
                    emit_touch_control_events(slot, TouchKind::Canceled, [0.0; 2], [0.0; 2], None, |path, value| {
                        self.push_input(path, value);
                    });
                }
            }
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
            for (id, window) in &self.windows {
                if let Err(error) = ios_scene::attach_window(window, Some(*id) == self.scene_key_window) {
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
                let key = self.windows.get(&id).is_some_and(|window| window.has_focus());
                self.report_window_focus(id, ios_scene::snapshot().window_focused(key));
            }
        }
    }
}
