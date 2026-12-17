#[cfg(not(target_arch = "wasm32"))]
use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
use crate::{RuntimeConfig, StartupError};

/// Where a player's frames go: to the window it opens, or only to the frame
/// targets its host renders into and reads back, presented on a screen the
/// host reports to the game in place of a window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PlayerOutput {
    #[default]
    Window,
    Offscreen(crate::OffscreenScreen),
}

/// The graphics device a player draws with: one it opens from its project's
/// graphics settings, or one its host has already opened, together with the
/// shader library baked for that device. A build with the `server` feature
/// opens no graphics device and ignores either choice.
#[derive(Clone, Default)]
pub enum PlayerGraphics {
    #[default]
    Open,
    #[cfg(all(not(target_arch = "wasm32"), feature = "acacia-rendering"))]
    Device {
        device: acacia_gpu::GpuDevice,
        shaders: std::sync::Arc<acacia_shader::ShaderLibrary>,
    },
}

/// Error assembling plugins or applying baked camera renderers through [`PlayerComposition`].
#[derive(Debug, thiserror::Error)]
pub enum PlayerCompositionError {
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    Startup(#[source] StartupError),
    #[cfg(feature = "acacia-rendering")]
    #[error("baked renderer pipeline payload is malformed: {0}")]
    MalformedBakedRenderer(#[source] acacia_render::RenderConfigError),
    #[cfg(feature = "acacia-rendering")]
    #[error("{0}")]
    ApplyRenderer(#[from] acacia_render::RenderConfigError),
}

/// The player's plugin assembly for a project that is not packed: the plugins
/// a packed player of the same project adds, in the same order, and the camera
/// renderers its build would bake.
#[cfg(not(target_arch = "wasm32"))]
pub struct PlayerComposition {
    config: RuntimeConfig,
}

#[cfg(not(target_arch = "wasm32"))]
impl PlayerComposition {
    pub fn new(engine_packages: Vec<String>, renderers: acacia_loader::RendererManifest, output: PlayerOutput) -> Self {
        Self {
            config: RuntimeConfig {
                engine_packages,
                renderers,
                output,
                ..RuntimeConfig::default()
            },
        }
    }

    /// Add the player's plugins to `app`, which already carries the default
    /// plugins, drawing with `graphics`.
    pub fn add_plugins(&self, app: &mut App, graphics: PlayerGraphics) -> Result<(), PlayerCompositionError> {
        crate::plugins::add_platform_plugins_for_config(app, &self.config, graphics);
        match app.world.get_resource::<StartupError>() {
            Some(failure) => Err(PlayerCompositionError::Startup(failure.clone())),
            None => Ok(()),
        }
    }

    /// Merge the project's camera renderers onto the pipelines the plugins
    /// built, as a packed player does once its settings are in and before its
    /// startup world loads.
    #[cfg(feature = "acacia-rendering")]
    pub fn apply_renderers(&self, app: &mut App) -> Result<(), PlayerCompositionError> {
        crate::world_boot::apply_project_renderer_merge(&mut app.world, &self.config)
    }

    /// Merge the project's camera renderers onto the pipelines the plugins
    /// built, as a packed player does once its settings are in and before its
    /// startup world loads.
    #[cfg(not(feature = "acacia-rendering"))]
    pub fn apply_renderers(&self, _app: &mut App) -> Result<(), PlayerCompositionError> {
        Ok(())
    }
}
