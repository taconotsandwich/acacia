//! The World View the renderer makes: headless, offscreen, its app and its
//! compiled project renderer. The package that draws the world registers it.

use acacia_editor_host::world_view::factory::WorldViewFactory;
use acacia_editor_host::world_view::{WorldView, WorldViewError, WorldViews};
use acacia_gpu::{GpuDevice, GraphicsConfig};

use crate::viewport::ViewportRenderer;

fn headless(width: u32, height: u32) -> Box<dyn WorldView> {
    Box::new(ViewportRenderer::new_without_gpu(width, height))
}

fn offscreen() -> Result<WorldViews, WorldViewError> {
    let gpu = GpuDevice::new_with_config(&offscreen_graphics_config()).map_err(|error| {
        WorldViewError::renderer(std::io::Error::other(format!(
            "Capture is unavailable: this session cannot open a GPU device: {error}"
        )))
    })?;
    let renderer =
        |width, height| Box::new(ViewportRenderer::new_with_gpu(width, height, gpu.clone())) as Box<dyn WorldView>;
    let thumb = acacia_editor_host::model_thumbnails::THUMBNAIL_RENDER_SIZE;
    Ok(WorldViews {
        viewport: renderer(1, 1),
        asset_preview: renderer(1, 1),
        game_view: renderer(1, 1),
        thumbnails: renderer(thumb, thumb),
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
        crate::viewport_world::authored_renderer::compile_project_renderer(project)
            .map(|config| {
                config.map(|config| {
                    Box::new(CompiledRenderer(config))
                        as Box<dyn acacia_editor_host::world_view::WorldViewConfiguration>
                })
            })
            .map_err(WorldViewError::renderer)
    },
};

struct CompiledRenderer(acacia_render::config::AcaciaRendererConfig);

impl acacia_editor_host::world_view::WorldViewConfiguration for CompiledRenderer {
    fn apply(&self, world: &mut acacia_ecs::World) -> Result<Vec<String>, WorldViewError> {
        crate::viewport::apply_renderer_configuration(world, &self.0).map_err(WorldViewError::renderer)
    }
}
