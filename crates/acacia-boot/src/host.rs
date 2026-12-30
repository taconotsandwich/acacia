use core::time::Duration;

use acacia_app::{App, AppExit, DefaultPlugins, ShutdownError, Time};
use acacia_node::NodePlugin;

use crate::scripts::AttachFailures;
use crate::{
    BootError, RunError, TickError, decode_boot_content, install_pending_script_attach_pass, load_startup_node,
    route_pending_scripts, wire_scripts,
};

static BOOT_LOCK: spin::Mutex<()> = spin::Mutex::new(());

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TickStatus {
    Running,
    Exit(i32),
}

pub struct Host {
    app: App,
    exit_code: Option<i32>,
}

impl Host {
    pub fn boot(image: &[u8], seed: [u8; 16]) -> Result<Self, BootError> {
        let _boot_guard = BOOT_LOCK.lock();
        acacia_core::set_fresh_id_seed(seed);
        let content = decode_boot_content(image)?;
        acacia_engine_identity::report_runtime(&content.manifest.engine_identity);

        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_plugin(NodePlugin);
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        acacia_spline::engine::install_splines(&mut app.world);

        let settings = acacia_app::load_scoped_settings_entries(
            &mut app.world,
            content.settings,
            acacia_app::UnownedProjectSettings::Defer,
        );
        if !settings.is_success() {
            return Err(BootError::Settings(settings.summary()));
        }
        wire_scripts(&mut app)?;
        let claims = acacia_app::ProjectSettingsClaims {
            managed: alloc::vec::Vec::new(),
            native: acacia_script_host::collect_linked_project_settings_claims(),
        };
        let finalized = acacia_app::finalize_project_settings(&mut app.world, &claims);
        if !finalized.is_success() {
            return Err(BootError::Settings(finalized.summary()));
        }
        if let Some((path, bytes)) = content.startup_node {
            load_startup_node(&mut app, &path, bytes)?;
        }
        route_pending_scripts(&mut app.world);
        install_pending_script_attach_pass(&mut app);

        Ok(Self { app, exit_code: None })
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    pub fn app_mut(&mut self) -> &mut App {
        &mut self.app
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn tick(&mut self, delta: Duration) -> Result<TickStatus, TickError> {
        if let Some(code) = self.exit_code {
            return Err(TickError::Exited(code));
        }
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
            .advance_before_schedule(delta);
        self.app.run_once();

        let failures = self
            .app
            .world
            .get_resource_mut::<AttachFailures>()
            .map(|mut failures| core::mem::take(&mut failures.0))
            .unwrap_or_default();
        if !failures.is_empty() {
            return Err(TickError::AttachFailures(failures));
        }

        let exit_code = self.app.world.resource::<AppExit>().exit_code();
        if let Some(code) = exit_code {
            self.exit_code = Some(code);
            Ok(TickStatus::Exit(code))
        } else {
            Ok(TickStatus::Running)
        }
    }

    pub fn shutdown(mut self) -> Result<(), ShutdownError> {
        self.app.shutdown()
    }
}

pub fn run_headless_once(image: &[u8], seed: [u8; 16]) -> Result<i32, RunError> {
    let status = run_ticks(image, seed, 1, Duration::ZERO)?;
    Ok(match status {
        TickStatus::Running => 0,
        TickStatus::Exit(code) => code,
    })
}

pub fn run_ticks(image: &[u8], seed: [u8; 16], ticks: usize, delta: Duration) -> Result<TickStatus, RunError> {
    let mut host = Host::boot(image, seed)?;
    let mut status = TickStatus::Running;
    let mut tick_error = None;
    for _ in 0..ticks {
        match host.tick(delta) {
            Ok(next) => {
                status = next;
                if matches!(status, TickStatus::Exit(_)) {
                    break;
                }
            }
            Err(error) => {
                tick_error = Some(error);
                break;
            }
        }
    }
    host.shutdown()?;
    if let Some(error) = tick_error {
        return Err(error.into());
    }
    Ok(status)
}
