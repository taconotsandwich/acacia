use acacia_scripting_core::script_commands;

pub(crate) struct DeferredDispatchGuard;

impl DeferredDispatchGuard {
    pub(crate) fn enter() -> Self {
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
