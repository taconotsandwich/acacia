macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_gpu::GpuDevice;
use acacia_loader::AssetServer;
use acacia_render::ViewHistoryStore;

use super::ViewportRenderer;

impl ViewportRenderer {
    /// Restart the editor camera's output histories for a new authored snapshot.
    #[doc(hidden)]
    pub fn cut_editor_camera(&mut self) {
        if let Some(mut store) = self.app.world.get_resource_mut::<ViewHistoryStore>() {
            store.cut_camera(self.camera);
        }
    }

    /// Whether the last rendered views need another frame on a usable device.
    #[doc(hidden)]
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

    #[doc(hidden)]

    $test_visibility fn needs_more_convergence_frames(&self) -> bool {
        self.app
            .world
            .get_resource::<ViewHistoryStore>()
            .is_some_and(|store| store.needs_more_convergence_frames())
    }

    #[doc(hidden)]

    $test_visibility fn invalidate_convergence(&self) {
        if let Some(store) = self.app.world.get_resource::<ViewHistoryStore>() {
            store.invalidate_convergence();
        }
    }

    pub(super) fn asset_server_busy(&self) -> bool {
        self.app
            .world
            .get_resource::<AssetServer>()
            .is_some_and(|server| {
                server.has_loads_in_flight() || server.has_pending_import_refreshes()
            })
    }

    #[doc(hidden)]

    $test_visibility fn track_asset_convergence(&mut self) {
        let pending = self.viewport_asset_status().loading != 0 || self.asset_server_busy();
        if self.convergence_assets_pending && !pending {
            self.invalidate_convergence();
        }
        self.convergence_assets_pending = pending;
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
