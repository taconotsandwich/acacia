use std::path::PathBuf;

use acacia_app::{App, LaunchValues};

use super::AppBootInfo;
use crate::launch::print_published;
use crate::{AppPreparationError, PlayerGraphics, StartupError, prepare_app_for_execution};

pub(crate) type AppBootHook<'a> =
    Box<dyn FnOnce(&mut App, &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + 'a>;

/// Inputs to the normal packed-project boot sequence. By default, data is
/// discovered beside the executable or in the application bundle.
#[derive(Default)]
pub struct AppBoot<'a> {
    data_dir: Option<PathBuf>,
    launch_values: LaunchValues,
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

    /// Start with the launch values the entry point made with
    /// [`launch_values`](crate::launch_values()). They are in the world before
    /// any plugin builds. Data discovery prefers the directory `data.dir`
    /// names when it exists; data selected with [`AppBoot::at`] ignores it.
    /// Either way `world.startup` names the world to start in, in place of the
    /// build's, and `instance.view` says whether a client opens a window.
    pub fn launch_values(mut self, values: LaunchValues) -> Self {
        self.launch_values = values;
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

/// Boot the project. The app prints each launch value it publishes as one line,
/// at the end of the frame or, for one still waiting then, as it shuts down.
pub fn build_app(boot: AppBoot<'_>) -> Result<App, AppPreparationError> {
    let mut app = App::new();
    // Hooks run in reverse order and end-of-frame systems in order, so
    // registering the one before boot and the other after it puts both behind
    // everything that can publish.
    app.add_shutdown_hook("published-launch-values", |world| {
        print_published(world);
        Ok(())
    });
    let mut app = assemble_app(
        app,
        boot,
        #[cfg(feature = "project-tests")]
        None,
    );
    app.schedule.add_frame_end_system(print_published);
    prepare_app_for_execution(app)
}

/// Boot the project for a test session. `data_dir` selects packed project data
/// as [`AppBoot::at`] does; `None` discovers it as [`AppBoot::default`] does,
/// applying `launch_values` as [`AppBoot::launch_values`] does.
///
/// The session prints no published launch value, because a test host's standard
/// output is its protocol. The values stay in the world for the test to read.
#[cfg(feature = "project-tests")]
pub fn build_test_app(
    data_dir: Option<PathBuf>,
    launch_values: LaunchValues,
    options: crate::TestAppOptions,
    before_script_attach: impl FnOnce(&mut App, &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>>,
) -> Result<App, AppPreparationError> {
    let boot = AppBoot {
        data_dir,
        launch_values,
        ..AppBoot::default()
    };
    prepare_app_for_execution(assemble_app(
        App::new(),
        boot.prepare(before_script_attach),
        Some(&options),
    ))
}

fn assemble_app(
    mut app: App,
    boot: AppBoot<'_>,
    #[cfg(feature = "project-tests")] options: Option<&crate::TestAppOptions>,
) -> App {
    #[cfg(feature = "scripting")]
    crate::retain_managed_pinvoke_exports();
    app.add_resource(boot.launch_values);
    if boot.data_dir.as_ref().is_some_and(|path| !path.is_absolute()) {
        StartupError::record(&mut app, "application data directory must be absolute");
        return app;
    }
    #[cfg(feature = "project-tests")]
    if options.is_some_and(|options| !options.user_root.is_absolute()) {
        StartupError::record(&mut app, "Player test user directory must be absolute");
        return app;
    }
    #[cfg(not(feature = "server"))]
    app.add_plugins(acacia_app::DefaultPlugins);
    #[cfg(feature = "server")]
    app.add_plugins(acacia_app::ServerPlugins);
    if let Some((data_dir, config)) = crate::project_boot::load_project(&mut app, boot.data_dir) {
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
        if app.world.get_resource::<StartupError>().is_some() {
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
        if app.world.get_resource::<StartupError>().is_none() {
            crate::inspect_remote::install_from_boot(&mut app);
        }
    }
    app
}

#[cfg(test)]
#[path = "../tests/boot.rs"]
mod tests;
