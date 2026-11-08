use std::cell::Cell;

use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::script_commands;

thread_local! {
    static SCRIPT_COMMAND_GUARD_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// Defers the structural commands of one managed dispatch over the world it
/// borrows. The commands are committed when the dispatch returns and rolled
/// back, releasing their reservations through that world, when it unwinds.
pub(crate) struct DeferredDispatchGuard<'w> {
    scope: Option<script_commands::DeferredWorldScope<'w>>,
}

impl<'w> DeferredDispatchGuard<'w> {
    pub(crate) fn enter(world: &'w mut World) -> Self {
        Self {
            scope: Some(script_commands::DeferredWorldScope::enter(world)),
        }
    }

    /// The borrowed world, reborrowed for one use.
    pub(crate) fn world(&mut self) -> &mut World {
        self.scope
            .as_mut()
            .expect("managed deferred dispatch scope missing")
            .world()
    }
}

impl Drop for DeferredDispatchGuard<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.scope
                .take()
                .expect("managed deferred dispatch scope missing")
                .commit();
        }
    }
}

/// One script dispatch pass over `world`.
///
/// [`dispatch`](Self::dispatch) binds the world for its managed crossings and
/// defers their structural commands; the rest of the pass, such as the flush,
/// runs on [`world`](Self::world) with no world bound. The outermost window
/// discards the pass's buffered commands if it drops without
/// [`commit`](Self::commit).
pub(crate) struct ScriptDispatchWindow<'w> {
    world: &'w mut World,
    committed: bool,
    owns_root: bool,
}

impl<'w> ScriptDispatchWindow<'w> {
    /// Open a window, or `None` when a script world is already bound on this
    /// thread.
    pub(crate) fn open(world: &'w mut World) -> Option<Self> {
        if world_ptr::current_world_address().is_some() {
            return None;
        }
        let owns_root = SCRIPT_COMMAND_GUARD_DEPTH.with(|depth| {
            let current = depth.get();
            depth.set(
                current
                    .checked_add(1)
                    .expect("script command guard depth overflow"),
            );
            current == 0
        });
        Some(Self {
            world,
            committed: false,
            owns_root,
        })
    }

    /// The window's world, reborrowed for host work outside the dispatch.
    pub(crate) fn world(&mut self) -> &mut World {
        &mut *self.world
    }

    /// Bind the world and run `dispatch` under a deferred dispatch scope.
    pub(crate) fn dispatch<R>(&mut self, dispatch: impl FnOnce(&mut World) -> R) -> R {
        world_ptr::enter_world(self.world, |scope| {
            scope.with_mut(|world| {
                let mut deferred = DeferredDispatchGuard::enter(world);
                dispatch(deferred.world())
            })
        })
        .expect("script dispatch window found a world bound on its thread")
    }

    pub(crate) fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for ScriptDispatchWindow<'_> {
    fn drop(&mut self) {
        if self.owns_root && !self.committed {
            super::sequential::discard_script_commands(self.world);
        }
        SCRIPT_COMMAND_GUARD_DEPTH.with(|depth| {
            let current = depth.get();
            debug_assert!(current > 0, "script command guard depth underflow");
            depth.set(current.saturating_sub(1));
        });
    }
}
