use acacia_app::App;

use crate::{AppPreparationError, PlayerBootInfo, RuntimeError, StartupFailure, TestAppOptions};

pub(super) struct WebTestBoot<'a> {
    pub options: TestAppOptions,
    pub data_dir: std::path::PathBuf,
    pub prepare: Box<dyn FnOnce(&mut App, &PlayerBootInfo) -> Result<(), String> + 'a>,
}

/// Owns the production browser application without starting its RAF loop.
/// Controlled advances use App's normal schedule and retained GPU device.
pub struct WebTestApp {
    pub app: App,
    surface: acacia_gpu::surface::Surface,
}

impl WebTestApp {
    pub fn into_parts(self) -> (App, acacia_gpu::surface::Surface) {
        (self.app, self.surface)
    }
}

pub async fn build_web_test_app(
    canvas_id: &str,
    data_base_url: &str,
    scripts_base_url: &str,
    options: TestAppOptions,
    before_script_attach: impl FnOnce(&mut App, &PlayerBootInfo) -> Result<(), String>,
) -> Result<WebTestApp, AppPreparationError> {
    if options.software_adapter.is_some() {
        return Err(AppPreparationError::Startup(StartupFailure::new(
            "browser tests cannot enforce a GPU adapter class",
        )));
    }
    super::init_logging();
    let canvas = super::canvas_by_id(canvas_id).map_err(preparation_error)?;
    let (config, catalog, provider, settings, script_metadata, startup_node) =
        super::load_web_boot_data(data_base_url, scripts_base_url)
            .await
            .map_err(preparation_error)?;
    let (app, surface) = super::build_web_app(
        config,
        catalog,
        provider,
        settings,
        script_metadata,
        startup_node,
        &canvas,
        Some(WebTestBoot {
            options,
            data_dir: data_base_url.into(),
            prepare: Box::new(before_script_attach),
        }),
    )
    .await
    .map_err(preparation_error)?;
    Ok(WebTestApp { app, surface })
}

fn preparation_error(error: RuntimeError) -> AppPreparationError {
    match error {
        RuntimeError::WebBootAndShutdown { boot, shutdown } => {
            AppPreparationError::StartupAndShutdown {
                startup: StartupFailure::new(boot.to_string()),
                shutdown,
            }
        }
        error => AppPreparationError::Startup(StartupFailure::new(error.to_string())),
    }
}
