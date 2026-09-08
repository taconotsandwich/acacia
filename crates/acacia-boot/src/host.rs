use alloc::string::ToString;
use core::time::Duration;

use acacia_app::{App, AppExit, DefaultPlugins, Time};
use acacia_node::NodePlugin;
use acacia_script_rs::ScriptManifest;

use crate::scripts::AttachFailures;
use crate::{
    decode_boot_content, install_pending_script_attach_pass, load_startup_node,
    route_pending_scripts, wire_scripts, BootError, RunError, ShutdownError, TickError,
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
    pub fn boot(
        image: &[u8],
        manifest: &'static ScriptManifest,
        seed: [u8; 16],
    ) -> Result<Self, BootError> {
        let _boot_guard = BOOT_LOCK.lock();
        acacia_core::set_fresh_id_seed(seed);
        let content = decode_boot_content(image)?;
        acacia_engine_identity::report_runtime(&content.manifest.engine_identity);

        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_plugin(NodePlugin);

        let settings = acacia_app::load_scoped_settings_tables(&mut app.world, content.settings);
        if !settings.is_success() {
            return Err(BootError::Settings(settings.summary()));
        }
        wire_scripts(&mut app, manifest)?;
        if let Some((path, bytes)) = content.startup_node {
            load_startup_node(&mut app, &path, bytes)?;
        }
        route_pending_scripts(&mut app.world);
        install_pending_script_attach_pass(&mut app);

        Ok(Self {
            app,
            exit_code: None,
        })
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
        self.app
            .world
            .resource_mut::<Time>()
            .advance_before_schedule(delta);
        self.app.run_once();

        let failures = self
            .app
            .world
            .get_resource_mut::<AttachFailures>()
            .map(|failures| core::mem::take(&mut failures.0))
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
        self.app
            .shutdown()
            .map_err(|error| ShutdownError(error.to_string()))
    }
}

pub fn run_headless_once(
    image: &[u8],
    manifest: &'static ScriptManifest,
    seed: [u8; 16],
) -> Result<i32, RunError> {
    let status = run_ticks(image, manifest, seed, 1, Duration::ZERO)?;
    Ok(match status {
        TickStatus::Running => 0,
        TickStatus::Exit(code) => code,
    })
}

pub fn run_ticks(
    image: &[u8],
    manifest: &'static ScriptManifest,
    seed: [u8; 16],
    ticks: usize,
    delta: Duration,
) -> Result<TickStatus, RunError> {
    let mut host = Host::boot(image, manifest, seed)?;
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
