use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::script_host::ScriptTypeId;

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

static SCHEDULE: Registry<ScheduleHooks> = Registry::new();
static SYSTEMS: Registry<SystemHooks> = Registry::new();
static DETACH: Registry<DetachHook> = Registry::new();

pub fn register_schedule_hooks<Owner: 'static>(hooks: ScheduleHooks) {
    SCHEDULE.register::<Owner>(hooks);
}

pub fn register_system_hooks<Owner: 'static>(hooks: SystemHooks) {
    SYSTEMS.register::<Owner>(hooks);
}

pub fn register_detach_hook<Owner: 'static>(hook: DetachHook) {
    DETACH.register::<Owner>(hook);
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
