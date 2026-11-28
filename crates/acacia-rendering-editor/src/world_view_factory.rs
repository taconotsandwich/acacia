//! The World View the renderer makes: headless, offscreen, its app and its
//! compiled project renderer. The package that draws the world registers it.

use acacia_editor_host::world_view::factory::WorldViewFactory;
use acacia_editor_host::world_view::{WorldView, WorldViews};
use acacia_gpu::{GpuDevice, GraphicsConfig};

use crate::viewport::ViewportRenderer;

fn headless(width: u32, height: u32) -> Box<dyn WorldView> {
    Box::new(ViewportRenderer::new_without_gpu(width, height))
}

fn offscreen() -> Result<WorldViews, String> {
    let gpu = GpuDevice::new_with_config(&offscreen_graphics_config()).map_err(|error| {
        format!("Capture is unavailable: this session cannot open a GPU device: {error}")
    })?;
    let renderer =
        || Box::new(ViewportRenderer::new_with_gpu(1, 1, gpu.clone())) as Box<dyn WorldView>;
    Ok(WorldViews {
        viewport: renderer(),
        asset_preview: renderer(),
        game_view: renderer(),
        thumbnails: renderer(),
    })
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

pub const WORLD_VIEW_FACTORY: WorldViewFactory = WorldViewFactory {
    package: "acacia-rendering",
    headless,
    offscreen,
    app: || crate::viewport_world::app::build_editor_viewport_app_with_gpu(None),
    compile_renderer: |project| {
        crate::viewport_world::authored_renderer::compile_project_renderer(project).map(|config| {
            config.map(|config| {
                Box::new(CompiledRenderer(config))
                    as Box<dyn acacia_editor_host::world_view::WorldViewConfiguration>
            })
        })
    },
};

struct CompiledRenderer(acacia_render::config::PipelineConfig);

impl acacia_editor_host::world_view::WorldViewConfiguration for CompiledRenderer {
    fn apply(&self, world: &mut acacia_ecs::World) -> Result<Vec<String>, String> {
        crate::viewport::apply_renderer_configuration(world, &self.0)
    }
}
