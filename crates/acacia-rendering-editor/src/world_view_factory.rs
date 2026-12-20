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
        compile_renderers(project).map(|manifest| {
            Some(Box::new(CompiledRenderers(manifest))
                as Box<dyn acacia_editor_host::world_view::WorldViewConfiguration>)
        })
    },
};

/// The camera renderers of the project at `project`, baked as a player of it
/// bakes them, for the editor's import target.
fn compile_renderers(project: &std::path::Path) -> Result<acacia_loader::RendererManifest, WorldViewError> {
    let packages = acacia_project::manifest::ProjectManifest::load(project)
        .and_then(|manifest| manifest.resolve_engine_packages())
        .map_err(WorldViewError::renderer)?;
    acacia_render::config::compile_project_renderers(
        project,
        &acacia_asset::ImportTarget::editor(),
        &acacia_runtime::render_feature_registry(packages.enabled()),
    )
    .map_err(|error| match error {
        acacia_render::config::ProjectRendererCompileError::MissingTargetManifest { .. } => {
            WorldViewError::MissingEditorImportManifest
        }
        other => WorldViewError::renderer(other),
    })
}

/// The project's baked camera renderers, which a World View assembles as a
/// player does.
pub(crate) struct CompiledRenderers(pub(crate) acacia_loader::RendererManifest);

impl acacia_editor_host::world_view::WorldViewConfiguration for CompiledRenderers {
    fn apply(&self, world: &mut acacia_ecs::World) -> Result<Vec<String>, WorldViewError> {
        acacia_render::config::assemble_renderers(world, &self.0)
            .map(|diagnostics| diagnostics.iter().map(ToString::to_string).collect())
            .map_err(WorldViewError::renderer)
    }
}
