use acacia_gpu::{GpuDevice, GraphicsConfig};

use super::EditorServices;
use crate::startup::renderers::{Renderers, initialize_renderers};
use crate::viewport_contract::ViewportRenderer;

impl EditorServices {
    /// Give a headless session a device, with no window to show it in, the first
    /// time something asks to see a frame. Opening one is slow and a machine may
    /// have none, so a session that never captures never pays for it, and one
    /// that cannot open it says why at each capture without trying again.
    pub(crate) fn ensure_offscreen_renderers(&self) -> Result<(), String> {
        if !self.agentic_board.headless() {
            return Ok(());
        }
        self.offscreen_renderers
            .get_or_init(|| self.open_offscreen_renderers())
            .clone()
    }

    fn open_offscreen_renderers(&self) -> Result<(), String> {
        let gpu = GpuDevice::new_with_config(&offscreen_graphics_config()).map_err(|error| {
            format!("Capture is unavailable: this session cannot open a GPU device: {error}")
        })?;
        let renderer = || ViewportRenderer::new_with_gpu(1, 1, gpu.clone());
        let mut renderers = Renderers {
            viewport: renderer(),
            asset_preview: renderer(),
            game_view: renderer(),
            // Headless sessions show no thumbnails, so this one only completes
            // the set.
            thumbnails: renderer(),
        };
        let mut session = self.session.borrow_mut();
        initialize_renderers(
            &mut session,
            &mut renderers,
            self.dock.borrow().user_paths(),
        );
        let (visible, _thumbnails) = renderers.into_world_views().split();
        self.render.replace_renderers(visible);
        self.render.reflect_authoring(&session)
    }
}

fn offscreen_graphics_config() -> GraphicsConfig {
    #[cfg(feature = "test-support")]
    {
        acacia_gpu_test_support::gpu_test_graphics_config()
    }
    #[cfg(not(feature = "test-support"))]
    {
        GraphicsConfig::default()
    }
}
