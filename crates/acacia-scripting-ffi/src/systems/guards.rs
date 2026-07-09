use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptFrameFn;
use acacia_scripting_core::script_commands;

/// Wrapper around the raw `World` pointer used by serialized dispatch helpers.
#[derive(Clone, Copy)]
pub(super) struct WorldPtr(pub(super) *mut World);

pub(super) struct DeferredDispatchGuard;

impl DeferredDispatchGuard {
    pub(super) fn enter() -> Self {
        script_commands::enter_deferred();
        Self
    }
}

impl Drop for DeferredDispatchGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = script_commands::take_commands();
            let _ = crate::domain_commands::take_domain_commands();
            script_commands::clear_world_commands();
        }
        script_commands::exit_deferred();
    }
}

pub(super) struct ManagedScriptFrameGuard {
    end: Option<ScriptFrameFn>,
}

impl ManagedScriptFrameGuard {
    pub(super) fn enter(begin: Option<ScriptFrameFn>, end: Option<ScriptFrameFn>) -> Self {
        if let Some(begin) = begin {
            unsafe { begin() };
        }
        Self { end }
    }
}

impl Drop for ManagedScriptFrameGuard {
    fn drop(&mut self) {
        if let Some(end) = self.end {
            unsafe { end() };
        }
    }
}
