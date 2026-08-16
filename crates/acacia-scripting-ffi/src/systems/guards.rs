use std::cell::Cell;

use acacia_scripting_core::script_commands;

thread_local! {
    static SCRIPT_COMMAND_GUARD_DEPTH: Cell<usize> = const { Cell::new(0) };
}

pub(crate) struct DeferredDispatchGuard {
    scope: Option<script_commands::DeferredCommandScope>,
}

pub(crate) struct ScriptCommandCommitGuard {
    committed: bool,
    owns_root: bool,
}

impl ScriptCommandCommitGuard {
    pub(crate) fn enter() -> Self {
        let owns_root = SCRIPT_COMMAND_GUARD_DEPTH.with(|depth| {
            let current = depth.get();
            depth.set(
                current
                    .checked_add(1)
                    .expect("script command guard depth overflow"),
            );
            current == 0
        });
        Self {
            committed: false,
            owns_root,
        }
    }

    pub(crate) fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for ScriptCommandCommitGuard {
    fn drop(&mut self) {
        if self.owns_root && !self.committed {
            super::sequential::discard_script_commands();
        }
        SCRIPT_COMMAND_GUARD_DEPTH.with(|depth| {
            let current = depth.get();
            debug_assert!(current > 0, "script command guard depth underflow");
            depth.set(current.saturating_sub(1));
        });
    }
}

impl DeferredDispatchGuard {
    pub(crate) fn enter(world: &mut acacia_ecs::World) -> Self {
        // SAFETY: managed dispatch keeps `world` live and exclusive until this
        // guard drops.
        let scope = unsafe {
            script_commands::DeferredCommandScope::enter_raw(world as *mut acacia_ecs::World)
        };
        Self { scope: Some(scope) }
    }
}

impl Drop for DeferredDispatchGuard {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.scope
                .take()
                .expect("managed deferred dispatch scope missing")
                .commit();
        }
    }
}
