use acacia_gpu::GpuDevice;
use acacia_loader::AssetServer;
use acacia_render::ViewHistoryStore;

use super::ViewportRenderer;

impl ViewportRenderer {
    /// Restart the editor camera's output histories for a new authored snapshot.
    pub fn cut_editor_camera(&mut self) {
        if let Some(store) = self.app.world.get_resource_mut::<ViewHistoryStore>() {
            store.cut_camera(self.camera);
        }
    }

    /// Whether the last rendered views need another frame on a usable device.
    pub fn needs_more_frames(&self) -> bool {
        !self.poisoned
            && self.gpu_ready()
            && self
                .app
                .world
                .get_resource::<GpuDevice>()
                .is_some_and(|gpu| !gpu.is_device_lost())
            && self
                .app
                .world
                .get_resource::<ViewHistoryStore>()
                .is_some_and(|store| store.needs_more_frames())
    }

    pub(super) fn needs_more_convergence_frames(&self) -> bool {
        self.app
            .world
            .get_resource::<ViewHistoryStore>()
            .is_some_and(|store| store.needs_more_convergence_frames())
    }

    pub(super) fn invalidate_convergence(&self) {
        if let Some(store) = self.app.world.get_resource::<ViewHistoryStore>() {
            store.invalidate_convergence();
        }
    }

    pub(super) fn track_asset_convergence(&mut self) {
        let pending = self.viewport_asset_status().loading != 0
            || self
                .app
                .world
                .get_resource::<AssetServer>()
                .is_some_and(|server| server.has_pending_import_refreshes());
        if self.convergence_assets_pending && !pending {
            self.invalidate_convergence();
        }
        self.convergence_assets_pending = pending;
    }
}
