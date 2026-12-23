#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "acacia-rendering", feature = "internal-window", not(feature = "server"))
))]
use acacia_app::App;

#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "acacia-rendering", feature = "internal-window", not(feature = "server"))
))]
use crate::RuntimeConfig;
#[cfg(not(target_arch = "wasm32"))]
use crate::StartupError;

/// Where a player's frames go: to the window it opens, only to the frame
/// targets its host renders into and reads back, presented on a screen the
/// host reports to the game in place of a window, or nowhere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PlayerOutput {
    #[default]
    Window,
    Offscreen(crate::OffscreenScreen),
    /// The player runs its game and draws nothing. It opens no window, no
    /// graphics device and no audio output, and reads no input device. The
    /// game sees a focused window of the size its player settings ask for.
    Headless,
}

/// The graphics device a player draws with: one it opens from its project's
/// graphics settings, or one its host has already opened, together with the
/// shader library baked for that device. A build with the `server` feature
/// and a player with [`PlayerOutput::Headless`] have no graphics device and
/// ignore either choice.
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
/// renderers its build would bake. Every player assembles its camera
/// renderers through [`PlayerComposition::apply_renderers`].
#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "acacia-rendering", feature = "internal-window", not(feature = "server"))
))]
pub struct PlayerComposition {
    pub(crate) config: RuntimeConfig,
}

#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "acacia-rendering", feature = "internal-window", not(feature = "server"))
))]
impl PlayerComposition {
    #[cfg(not(target_arch = "wasm32"))]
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
    #[cfg(not(target_arch = "wasm32"))]
    pub fn add_plugins(&self, app: &mut App, graphics: PlayerGraphics) -> Result<(), PlayerCompositionError> {
        crate::plugins::add_platform_plugins_for_config(app, &self.config, graphics);
        match app.world.get_resource::<StartupError>() {
            Some(failure) => Err(PlayerCompositionError::Startup(failure.clone())),
            None => Ok(()),
        }
    }

    /// Make the game's window the one the project's loaded player settings
    /// describe, titled `project_name`, as a packed player does once its
    /// settings are in. With [`PlayerOutput::Headless`] the game sees it at the
    /// size they ask for; with [`PlayerOutput::Offscreen`] it keeps the screen
    /// its host presents on.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn apply_window_settings(&self, app: &mut App, project_name: &str) {
        if self.config.output == PlayerOutput::Headless {
            let screen = crate::offscreen_screen::headless_screen(&app.world);
            crate::set_offscreen_screen(&mut app.world, screen);
        }
        crate::apply_window_settings(&mut app.world, project_name);
    }

    /// Assemble the camera renderers from what the plugins registered and
    /// the project's baked renderers, as a packed player does once its
    /// settings are in and before its startup world loads. Each feature a
    /// renderer draws without is logged once. A player without a renderer,
    /// and a server, assembles none.
    pub fn apply_renderers(&self, app: &mut App) -> Result<(), PlayerCompositionError> {
        #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
        {
            use acacia_render::RenderConfigError;
            let diagnostics = acacia_render::config::assemble_renderers(&mut app.world, &self.config.renderers)
                .map_err(|error| match error {
                    RenderConfigError::Binary(_) | RenderConfigError::Value(_) => {
                        PlayerCompositionError::MalformedBakedRenderer(error)
                    }
                    error => PlayerCompositionError::ApplyRenderer(error),
                })?;
            for diagnostic in diagnostics {
                tracing::error!("project renderer: {diagnostic}");
            }
        }
        let _ = app;
        Ok(())
    }
}
