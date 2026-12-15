use std::path::PathBuf;

use acacia_app::App;

use super::AppBootInfo;
use crate::{AppPreparationError, EnvOverrides, PlayerGraphics, StartupFailure, prepare_app_for_execution};

pub(crate) type AppBootHook<'a> =
    Box<dyn FnOnce(&mut App, &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + 'a>;

/// Inputs to the normal packed-project boot sequence. By default, data is
/// discovered beside the executable or in the application bundle.
#[derive(Default)]
pub struct AppBoot<'a> {
    data_dir: Option<PathBuf>,
    overrides: EnvOverrides,
    prepare: Option<AppBootHook<'a>>,
    graphics: PlayerGraphics,
}

impl<'a> AppBoot<'a> {
    /// Select packed project data explicitly. A missing or invalid directory
    /// fails startup; it never falls back to another project's data.
    pub fn at(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: Some(data_dir.into()),
            ..Self::default()
        }
    }

    /// Apply the user overrides the entry point read from its environment.
    /// Data discovery prefers `overrides.data_dir` when it exists; data
    /// selected with [`AppBoot::at`] ignores it.
    pub fn overrides(mut self, overrides: EnvOverrides) -> Self {
        self.overrides = overrides;
        self
    }

    /// Draw with `graphics` in place of the device the project's graphics
    /// settings would open.
    pub fn graphics(mut self, graphics: PlayerGraphics) -> Self {
        self.graphics = graphics;
        self
    }

    /// Install application services after packages, assets, and the startup
    /// world load, before any authored script attaches. The callback runs on
    /// the host thread and may borrow host state that is not Send.
    pub fn prepare(
        mut self,
        prepare: impl FnOnce(&mut App, &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + 'a,
    ) -> Self {
        self.prepare = Some(Box::new(prepare));
        self
    }
}

pub fn build_app(boot: AppBoot<'_>) -> Result<App, AppPreparationError> {
    prepare_app_for_execution(assemble_app(
        boot,
        #[cfg(feature = "project-tests")]
        None,
    ))
}

/// Boot the project for a test session. `data_dir` selects packed project data
/// as [`AppBoot::at`] does; `None` discovers it as [`AppBoot::default`] does,
/// applying `overrides` as [`AppBoot::overrides`] does.
#[cfg(feature = "project-tests")]
pub fn build_test_app(
    data_dir: Option<PathBuf>,
    overrides: EnvOverrides,
    options: crate::TestAppOptions,
    before_script_attach: impl FnOnce(&mut App, &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>>,
) -> Result<App, AppPreparationError> {
    let boot = AppBoot {
        data_dir,
        overrides,
        ..AppBoot::default()
    };
    prepare_app_for_execution(assemble_app(boot.prepare(before_script_attach), Some(&options)))
}

fn assemble_app(boot: AppBoot<'_>, #[cfg(feature = "project-tests")] options: Option<&crate::TestAppOptions>) -> App {
    #[cfg(feature = "scripting")]
    crate::retain_managed_pinvoke_exports();
    let mut app = App::new();
    if boot.data_dir.as_ref().is_some_and(|path| !path.is_absolute()) {
        StartupFailure::record(&mut app, "application data directory must be absolute");
        return app;
    }
    #[cfg(feature = "project-tests")]
    if options.is_some_and(|options| !options.user_root.is_absolute()) {
        StartupFailure::record(&mut app, "Player test user directory must be absolute");
        return app;
    }
    #[cfg(not(feature = "server"))]
    app.add_plugins(acacia_app::DefaultPlugins);
    #[cfg(feature = "server")]
    app.add_plugins(acacia_app::ServerPlugins);
    #[cfg(feature = "server")]
    crate::world_boot::install_server_node_load_policy(&mut app);
    if let Some((data_dir, config)) = crate::project_boot::load_project(&mut app, boot.data_dir, &boot.overrides) {
        #[cfg(feature = "project-tests")]
        let config = {
            let mut config = config;
            if let Some(policy) = options.and_then(|options| options.software_adapter) {
                config.graphics.software_adapter = policy;
            }
            config
        };
        // Resolve packages before creating the GPU and render pipelines.
        crate::plugins::add_platform_plugins_for_config(&mut app, &config, boot.graphics);
        if app.world.get_resource::<StartupFailure>().is_some() {
            return app;
        }
        crate::project_boot::boot_project(
            &mut app,
            &data_dir,
            config,
            boot.prepare,
            #[cfg(feature = "project-tests")]
            options,
        );
        #[cfg(feature = "remote-inspection")]
        if app.world.get_resource::<StartupFailure>().is_none() {
            crate::inspect_remote::install_from_boot(&mut app, &boot.overrides);
        }
    }
    app
}

#[cfg(test)]
#[path = "../tests/boot.rs"]
mod tests;
