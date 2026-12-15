use std::fmt;

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::script_host::ScriptTypeId;

pub mod data_assets;

/// Failure reported by an administrative reset hook.
#[derive(Debug)]
pub enum AdministrativeResetError {
    /// A global lock protecting administrative state was poisoned.
    LockPoisoned { resource: &'static str },
    /// A package reset hook failed with an underlying error.
    Hook {
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl fmt::Display for AdministrativeResetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LockPoisoned { resource } => write!(f, "administrative reset failed: {resource} lock is poisoned"),
            Self::Hook { source } => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for AdministrativeResetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::LockPoisoned { .. } => None,
            Self::Hook { source } => Some(source.as_ref()),
        }
    }
}

pub type AdministrativeResetHook = fn() -> Result<(), AdministrativeResetError>;

mod registry;
pub(crate) use registry::Registry;
mod typed;
pub(crate) use typed::TypedRegistry;

#[derive(Clone, Copy, Default)]
pub struct ScheduleHooks {
    pub before_dispatch: Option<fn(&mut App)>,
    pub after_transitions: Option<fn(&mut App)>,
    pub after_signals: Option<fn(&mut App)>,
}

#[derive(Clone, Copy, Default)]
pub struct SystemHooks {
    pub fixed_step: Option<fn(&mut World)>,
    pub input_providers: Option<fn(&mut World)>,
}

pub type DetachHook = fn(&mut World, Entity, ScriptTypeId, u64);
pub type PluginBuildHook = fn();

static SCHEDULE: Registry<ScheduleHooks> = Registry::new();
static SYSTEMS: Registry<SystemHooks> = Registry::new();
static DETACH: Registry<DetachHook> = Registry::new();
static PLUGIN_BUILD: Registry<PluginBuildHook> = Registry::new();
static ADMINISTRATIVE_RESETS: AdministrativeResets = AdministrativeResets::new();

pub(crate) struct AdministrativeResets(Registry<AdministrativeResetHook>);

impl AdministrativeResets {
    pub(crate) const fn new() -> Self {
        Self(Registry::new())
    }

    pub(crate) fn register<Owner: 'static>(&self, hook: AdministrativeResetHook) {
        self.0.register::<Owner>(hook);
    }

    pub(crate) fn run(&self) -> Result<(), AdministrativeResetError> {
        self.0.callbacks().into_iter().try_for_each(|hook| hook())
    }
}

pub fn register_administrative_reset_hook<Owner: 'static>(hook: AdministrativeResetHook) {
    ADMINISTRATIVE_RESETS.register::<Owner>(hook);
}

pub fn reset_administrative_state() -> Result<(), AdministrativeResetError> {
    ADMINISTRATIVE_RESETS.run()
}

pub fn register_schedule_hooks<Owner: 'static>(hooks: ScheduleHooks) {
    SCHEDULE.register::<Owner>(hooks);
}

pub fn register_system_hooks<Owner: 'static>(hooks: SystemHooks) {
    SYSTEMS.register::<Owner>(hooks);
}

pub fn register_detach_hook<Owner: 'static>(hook: DetachHook) {
    DETACH.register::<Owner>(hook);
}

pub fn register_plugin_build_hook<Owner: 'static>(hook: PluginBuildHook) {
    PLUGIN_BUILD.register::<Owner>(hook);
}

pub(crate) fn schedule_hooks() -> Vec<ScheduleHooks> {
    SCHEDULE.callbacks()
}

pub(crate) fn system_hooks() -> Vec<SystemHooks> {
    SYSTEMS.callbacks()
}

pub(crate) fn detach_hooks() -> Vec<DetachHook> {
    DETACH.callbacks()
}

pub(crate) fn plugin_build_hooks() -> Vec<PluginBuildHook> {
    PLUGIN_BUILD.callbacks()
}
